use soroban_sdk::{
    Address, IntoVal, InvokeError, Map, Symbol, TryFromVal, Val, Vec, map, symbol_short,
    testutils::{Events, MockAuthInvoke},
    token::TokenClient,
    vec,
    xdr::{ContractEventBody, ScVal, SorobanAuthorizationEntry, SorobanCredentials},
};

use crate::{
    GuardError, OutflowGuardClient, Withdrawal,
    state::{self, AssetState, MAX_PENDING, StorageKey},
    test_support::{ControllerClient, Fixture, fixture},
};

fn asset(f: &Fixture, token: &Address) -> AssetState {
    f.env
        .as_contract(&f.guard, || state::load_asset(&f.env, token).unwrap().1)
}

fn request(f: &Fixture, token: &Address, amount: i128) -> Withdrawal {
    ControllerClient::new(&f.env, &f.controller).request(&f.guard, token, &f.recipient, &amount)
}

fn guardian_cancel(f: &Fixture, id: u64) -> Result<i128, Result<GuardError, InvokeError>> {
    // The fixture uses an account, not a contract signer. Model it as the transaction
    // source in this test host, with one exact invocation authorized and no subcalls.
    let host = f.env.host();
    let previous = host.source_account_address().unwrap().map(|source| {
        Address::try_from_val(&f.env, &Val::from(source))
            .unwrap()
            .try_into()
            .unwrap()
    });
    host.set_source_account((&f.guardian).try_into().unwrap())
        .unwrap();
    let result = OutflowGuardClient::new(&f.env, &f.guard)
        .set_auths(&[SorobanAuthorizationEntry {
            credentials: SorobanCredentials::SourceAccount,
            root_invocation: MockAuthInvoke {
                contract: &f.guard,
                fn_name: "cancel",
                args: (id,).into_val(&f.env),
                sub_invokes: &[],
            }
            .into(),
        }])
        .try_cancel(&id);
    match previous {
        Some(source) => host.set_source_account(source).unwrap(),
        None => host.remove_source_account().unwrap(),
    }
    result.map(|value| value.unwrap())
}

#[test]
fn only_guardian_cancels_and_releases_the_reservation_without_payment() {
    let f = fixture();
    let guard = OutflowGuardClient::new(&f.env, &f.guard);
    assert_eq!(
        request(&f, &f.token, 60),
        Withdrawal {
            paid: 10,
            queued: Some(1),
        }
    );
    let original = asset(&f, &f.token);
    assert_eq!((original.reserved, original.pending_count), (50, 1));
    let pending = guard.pending(&1).unwrap();
    assert_eq!(pending.remaining, 50);

    assert_eq!(guard.try_cancel(&1), Err(Err(InvokeError::Abort)));
    assert!(f.env.events().all().events().is_empty());
    assert_eq!(guard.pending(&1), Some(pending));
    assert_eq!(asset(&f, &f.token), original);

    assert_eq!(guardian_cancel(&f, 1), Ok(50));
    // Read events before any further invocation, including read-only calls.
    let events = f.env.events().all();
    assert_eq!(events.events().len(), 1);
    let guard_events = events.filter_by_contract(&f.guard);
    let ContractEventBody::V0(event) = &guard_events.events().first().unwrap().body;
    let topics: Vec<Val> = vec![&f.env, symbol_short!("cancelled").into_val(&f.env)];
    assert_eq!(event.topics, topics.into());
    let data: Map<Symbol, Val> = map![
        &f.env,
        (symbol_short!("id"), 1_u64.into_val(&f.env)),
        (symbol_short!("token"), f.token.into_val(&f.env)),
        (symbol_short!("released"), 50_i128.into_val(&f.env)),
    ];
    let data: Val = data.into_val(&f.env);
    assert_eq!(event.data, ScVal::try_from_val(&f.env, &data).unwrap());

    assert_eq!(guard.pending(&1), None);
    let remaining = asset(&f, &f.token);
    assert_eq!((remaining.reserved, remaining.pending_count), (0, 0));
    assert_eq!(remaining.window, original.window);
    assert_eq!(remaining.window.headroom(1000, 120, 10), Ok(0));
    let token = TokenClient::new(&f.env, &f.token);
    assert_eq!(token.balance(&f.guard), 90);
    assert_eq!(token.balance(&f.recipient), 10);

    assert_eq!(guardian_cancel(&f, 1), Err(Ok(GuardError::QueueNotFound)));
    assert!(f.env.events().all().events().is_empty());
    assert_eq!(asset(&f, &f.token), remaining);
}

#[test]
fn cancellation_preserves_the_other_pending_entries_and_budgets() {
    let f = fixture();
    let guard = OutflowGuardClient::new(&f.env, &f.guard);
    assert_eq!(request(&f, &f.token, 60).queued, Some(1));
    assert_eq!(request(&f, &f.token, 20).queued, Some(2));
    assert_eq!(request(&f, &f.second_token, 30).queued, Some(3));
    let other = guard.pending(&2).unwrap();
    let second = guard.pending(&3).unwrap();
    let original_window = asset(&f, &f.token).window;
    let second_asset = asset(&f, &f.second_token);

    assert_eq!(guardian_cancel(&f, 1), Ok(50));
    assert_eq!(guard.pending(&1), None);
    assert_eq!(guard.pending(&2), Some(other));
    assert_eq!(guard.pending(&3), Some(second));
    let remaining = asset(&f, &f.token);
    assert_eq!((remaining.reserved, remaining.pending_count), (20, 1));
    assert_eq!(remaining.window, original_window);
    assert_eq!(asset(&f, &f.second_token), second_asset);
    assert_eq!(request(&f, &f.token, 1).queued, Some(4));
}

#[test]
fn cancellation_rejects_inconsistent_reservation_state_without_changes() {
    let f = fixture();
    let guard = OutflowGuardClient::new(&f.env, &f.guard);
    assert_eq!(request(&f, &f.token, 60).queued, Some(1));
    let original = asset(&f, &f.token);
    let pending = guard.pending(&1);

    // Invalid after subtraction: no count to remove, negative reserve, leftover reserve
    // at zero count, or a remaining entry with no reserve. The last pair is already invalid.
    for (reserved, pending_count) in [(0, 0), (49, 1), (51, 1), (50, 2), (100, MAX_PENDING + 1)] {
        let inconsistent = AssetState {
            reserved,
            pending_count,
            returnable: 0,
            window: original.window.clone(),
        };
        f.env.as_contract(&f.guard, || {
            state::save_asset(&f.env, &f.token, &inconsistent);
        });

        assert_eq!(guardian_cancel(&f, 1), Err(Ok(GuardError::Invariant)));
        assert!(f.env.events().all().events().is_empty());
        assert_eq!(guard.pending(&1), pending);
        let raw: AssetState = f.env.as_contract(&f.guard, || {
            f.env
                .storage()
                .persistent()
                .get(&StorageKey::Asset(f.token.clone()))
                .unwrap()
        });
        assert_eq!(raw, inconsistent);
    }
}
