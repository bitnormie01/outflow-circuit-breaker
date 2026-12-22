use soroban_sdk::{
    Address, Error, IntoVal, Map, Symbol, TryFromVal, Val, map, symbol_short,
    testutils::{Events, Ledger, MockAuthInvoke},
    token::TokenClient,
    vec,
    xdr::{SorobanAuthorizationEntry, SorobanCredentials},
};

use crate::{
    GuardError, OutflowGuardClient, Withdrawal,
    state::{self, AssetState, StorageKey},
    test_support::{ControllerClient, Fixture, fixture, fixture_with_balance},
};

fn asset(f: &Fixture) -> AssetState {
    f.env
        .as_contract(&f.guard, || state::load_asset(&f.env, &f.token).unwrap().1)
}

fn next_id(f: &Fixture) -> u64 {
    f.env.as_contract(&f.guard, || {
        f.env.storage().instance().get(&StorageKey::NextId).unwrap()
    })
}

fn request_to(f: &Fixture, recipient: &Address, amount: i128) -> Withdrawal {
    ControllerClient::new(&f.env, &f.controller).request(&f.guard, &f.token, recipient, &amount)
}

fn request(f: &Fixture, amount: i128) -> Withdrawal {
    request_to(f, &f.recipient, amount)
}

fn guardian_cancel(f: &Fixture, id: u64) -> i128 {
    // Authorize exactly this cancellation using the synthetic guardian account as
    // the transaction source. This does not mock authorization for settlement.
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
    result.unwrap().unwrap()
}

fn assert_settled_event(f: &Fixture, id: u64, paid: i128, remaining: i128) {
    let events = f.env.events().all().filter_by_contract(&f.guard);
    let data: Map<Symbol, Val> = map![
        &f.env,
        (symbol_short!("id"), id.into_val(&f.env)),
        (symbol_short!("token"), f.token.into_val(&f.env)),
        (symbol_short!("recipient"), f.recipient.into_val(&f.env)),
        (symbol_short!("paid"), paid.into_val(&f.env)),
        (symbol_short!("remaining"), remaining.into_val(&f.env)),
    ];
    assert_eq!(
        events,
        vec![
            &f.env,
            (
                f.guard.clone(),
                vec![&f.env, symbol_short!("settled").into_val(&f.env)],
                data.into_val(&f.env),
            ),
        ]
    );
}

#[test]
fn waits_for_review_and_the_old_bucket_then_shares_new_debt_with_requests() {
    let f = fixture();
    let guard = OutflowGuardClient::new(&f.env, &f.guard);
    assert_eq!(
        request(&f, 35),
        Withdrawal {
            paid: 10,
            queued: Some(1),
        }
    );
    let mut pending = guard.pending(&1).unwrap();
    assert_eq!((pending.remaining, pending.ready_at), (25, 1120));
    let before = asset(&f);
    for (time, error) in [
        (1119, GuardError::TooEarly),
        (1120, GuardError::NoHeadroom),
        (1128, GuardError::NoHeadroom),
    ] {
        f.env.ledger().set_timestamp(time);
        assert_eq!(guard.try_settle(&1), Err(Ok(error)));
        assert!(f.env.events().all().events().is_empty());
        assert_eq!(guard.pending(&1), Some(pending.clone()));
        assert_eq!(asset(&f), before);
    }

    f.env.ledger().set_timestamp(1129);
    assert_eq!(guard.settle(&1), 10);
    assert_settled_event(&f, 1, 10, 15);
    pending.remaining = 15;
    assert_eq!(guard.pending(&1), Some(pending));
    let after = asset(&f);
    assert_eq!((after.reserved, after.pending_count), (15, 1));
    assert_eq!(after.window.headroom(1129, 120, 10), Ok(0));
    let token = TokenClient::new(&f.env, &f.token);
    assert_eq!(token.balance(&f.guard), 80);
    assert_eq!(token.balance(&f.recipient), 20);

    assert_eq!(
        request(&f, 1),
        Withdrawal {
            paid: 0,
            queued: Some(2),
        }
    );
    assert_eq!(token.balance(&f.recipient), 20);
}

#[test]
fn settles_at_ready_at_then_partially_and_finally_without_reusing_the_id() {
    let f = fixture();
    let guard = OutflowGuardClient::new(&f.env, &f.guard);
    f.env.ledger().set_timestamp(1009);
    assert_eq!(request(&f, 35).queued, Some(1));
    let mut pending = guard.pending(&1).unwrap();
    assert_eq!(pending.ready_at, 1129);

    let token = TokenClient::new(&f.env, &f.token);
    for (time, paid, remaining, recipient_balance) in
        [(1129, 10, 15, 20), (1249, 10, 5, 30), (1369, 5, 0, 35)]
    {
        f.env.ledger().set_timestamp(time);
        assert_eq!(guard.settle(&1), paid);
        assert_settled_event(&f, 1, paid, remaining);
        pending.remaining = remaining;
        assert_eq!(guard.pending(&1), (remaining > 0).then(|| pending.clone()));
        let after = asset(&f);
        assert_eq!(
            (after.reserved, after.pending_count),
            (remaining, u32::from(remaining > 0))
        );
        assert_eq!(after.window.headroom(time, 120, 10), Ok(10 - paid));
        assert_eq!(token.balance(&f.guard), 100 - recipient_balance);
        assert_eq!(token.balance(&f.recipient), recipient_balance);
    }

    let terminal = asset(&f);
    assert_eq!(guard.try_settle(&1), Err(Ok(GuardError::QueueNotFound)));
    assert!(f.env.events().all().events().is_empty());
    assert_eq!(asset(&f), terminal);
    assert_eq!(next_id(&f), 2);
}

#[test]
fn cancelling_a_partially_settled_entry_releases_only_its_remaining_reservation() {
    let f = fixture();
    let guard = OutflowGuardClient::new(&f.env, &f.guard);
    assert_eq!(request(&f, 35).queued, Some(1));
    f.env.ledger().set_timestamp(1129);
    assert_eq!(guard.settle(&1), 10);
    let charged_window = asset(&f).window;

    assert_eq!(guardian_cancel(&f, 1), 15);
    assert_eq!(guard.pending(&1), None);
    assert_eq!(guard.try_settle(&1), Err(Ok(GuardError::QueueNotFound)));
    let after = asset(&f);
    assert_eq!((after.reserved, after.pending_count), (0, 0));
    assert_eq!(after.window, charged_window);
    assert_eq!(after.window.headroom(1129, 120, 10), Ok(0));
    let token = TokenClient::new(&f.env, &f.token);
    assert_eq!(token.balance(&f.guard), 80);
    assert_eq!(token.balance(&f.recipient), 20);
    assert_eq!(next_id(&f), 2);
}

#[test]
fn missing_recipient_trustline_rolls_back_the_sac_payment_and_guard_state() {
    let f = fixture();
    let guard = OutflowGuardClient::new(&f.env, &f.guard);
    assert_eq!(request(&f, 10).paid, 10);
    assert_eq!(
        request_to(&f, &f.guardian, 25),
        Withdrawal {
            paid: 0,
            queued: Some(1),
        }
    );
    let pending = guard.pending(&1);
    let before = asset(&f);
    let token = TokenClient::new(&f.env, &f.token);
    let no_trustline = Error::from_contract_error(13);
    assert_eq!(token.try_balance(&f.guardian), Err(Ok(no_trustline)));

    f.env.ledger().set_timestamp(1129);
    // Use the raw error type because the SAC's error is not a GuardError.
    assert_eq!(
        f.env.try_invoke_contract::<i128, Error>(
            &f.guard,
            &symbol_short!("settle"),
            (1_u64,).into_val(&f.env),
        ),
        Err(Ok(no_trustline))
    );
    assert!(f.env.events().all().events().is_empty());
    assert_eq!(guard.pending(&1), pending);
    assert_eq!(asset(&f), before);
    assert_eq!(next_id(&f), 2);
    assert_eq!(token.balance(&f.guard), 90);
    assert_eq!(token.balance(&f.recipient), 10);
    assert_eq!(token.try_balance(&f.guardian), Err(Ok(no_trustline)));

    assert_eq!(
        request(&f, 11),
        Withdrawal {
            paid: 10,
            queued: Some(2),
        }
    );
}

#[test]
fn undercollateralized_fixture_fails_closed_but_still_allows_cancellation() {
    let f = fixture_with_balance(35);
    let guard = OutflowGuardClient::new(&f.env, &f.guard);
    assert_eq!(request(&f, 35).queued, Some(1));
    // Model a shortfall in the local fixture while keeping the queue and the
    // recorded reservation in agreement. There is no public state override.
    f.env.as_contract(&f.guard, || {
        let mut pending = state::pending(&f.env, 1).unwrap();
        let (_, mut asset) = state::load_asset(&f.env, &f.token).unwrap();
        pending.remaining = 26;
        asset.reserved = pending.remaining;
        state::save_pending(&f.env, &pending);
        state::save_asset(&f.env, &f.token, &asset);
    });
    let before = asset(&f);
    let pending = guard.pending(&1);

    f.env.ledger().set_timestamp(1129);
    assert_eq!(guard.try_settle(&1), Err(Ok(GuardError::Invariant)));
    assert!(f.env.events().all().events().is_empty());
    assert_eq!(guard.pending(&1), pending);
    assert_eq!(asset(&f), before);
    assert_eq!(next_id(&f), 2);

    assert_eq!(guardian_cancel(&f, 1), 26);
    assert_eq!(guard.pending(&1), None);
    let after = asset(&f);
    assert_eq!((after.reserved, after.pending_count), (0, 0));
    assert_eq!(after.window, before.window);
    let token = TokenClient::new(&f.env, &f.token);
    assert_eq!(token.balance(&f.guard), 25);
    assert_eq!(token.balance(&f.recipient), 10);
}
