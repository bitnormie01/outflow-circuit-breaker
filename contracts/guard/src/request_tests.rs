use soroban_sdk::{
    Address, Error, IntoVal, Map, Symbol, Val, map, symbol_short,
    testutils::{Address as _, Events, Ledger},
    token::TokenClient,
    vec,
};

use crate::{
    GuardError, OutflowGuardClient, Pending, Withdrawal,
    state::{self, AssetState, StorageKey},
    test_support::{ControllerClient, Fixture, fixture, fixture_with_balance},
};

fn asset(f: &Fixture, token: &Address) -> AssetState {
    f.env
        .as_contract(&f.guard, || state::load_asset(&f.env, token).unwrap().1)
}

fn next_id(f: &Fixture) -> u64 {
    f.env.as_contract(&f.guard, || {
        f.env.storage().instance().get(&StorageKey::NextId).unwrap()
    })
}

fn controller(f: &Fixture) -> ControllerClient<'_> {
    ControllerClient::new(&f.env, &f.controller)
}

fn request(f: &Fixture, amount: i128) -> Withdrawal {
    controller(f).request(&f.guard, &f.token, &f.recipient, &amount)
}

fn assert_rejected(
    f: &Fixture,
    token: &Address,
    recipient: &Address,
    amount: i128,
    error: GuardError,
) {
    assert_eq!(
        controller(f).try_request(&f.guard, token, recipient, &amount),
        Err(Ok(Error::from_contract_error(error as u32)))
    );
}

#[test]
fn controller_pays_cap_and_reserves_funded_excess_with_separate_token_budgets() {
    let f = fixture();
    let guard = OutflowGuardClient::new(&f.env, &f.guard);
    assert_eq!(
        request(&f, 60),
        Withdrawal {
            paid: 10,
            queued: Some(1)
        }
    );
    let events = f.env.events().all().filter_by_contract(&f.guard);
    let paid: Map<Symbol, Val> = map![
        &f.env,
        (symbol_short!("token"), f.token.into_val(&f.env)),
        (symbol_short!("recipient"), f.recipient.into_val(&f.env)),
        (symbol_short!("amount"), 10_i128.into_val(&f.env)),
    ];
    let queued: Map<Symbol, Val> = map![
        &f.env,
        (symbol_short!("id"), 1_u64.into_val(&f.env)),
        (symbol_short!("token"), f.token.into_val(&f.env)),
        (symbol_short!("recipient"), f.recipient.into_val(&f.env)),
        (symbol_short!("remaining"), 50_i128.into_val(&f.env)),
        (symbol_short!("ready_at"), 1120_u64.into_val(&f.env)),
    ];
    let topic = |name: Symbol| vec![&f.env, name.into_val(&f.env)];
    assert_eq!(
        events,
        vec![
            &f.env,
            (
                f.guard.clone(),
                topic(symbol_short!("paid")),
                paid.into_val(&f.env)
            ),
            (
                f.guard.clone(),
                topic(symbol_short!("queued")),
                queued.into_val(&f.env)
            ),
        ]
    );

    assert_eq!(
        guard.pending(&1),
        Some(Pending {
            id: 1,
            token: f.token.clone(),
            recipient: f.recipient.clone(),
            remaining: 50,
            ready_at: 1120,
        })
    );
    let token = TokenClient::new(&f.env, &f.token);
    assert_eq!(token.balance(&f.guard), 90);
    assert_eq!(token.balance(&f.recipient), 10);
    assert_eq!(next_id(&f), 2);
    let first = asset(&f, &f.token);
    assert_eq!((first.reserved, first.pending_count), (50, 1));
    assert_eq!(first.window.headroom(1000, 120, 10), Ok(0));
    let second = asset(&f, &f.second_token);
    assert_eq!((second.reserved, second.pending_count), (0, 0));
    assert_eq!(second.window.headroom(1000, 120, 10), Ok(10));
    assert_eq!(
        controller(&f).request(&f.guard, &f.second_token, &f.recipient, &10),
        Withdrawal {
            paid: 10,
            queued: None
        }
    );
    let second_token = TokenClient::new(&f.env, &f.second_token);
    assert_eq!(second_token.balance(&f.guard), 90);
    assert_eq!(second_token.balance(&f.recipient), 10);
    assert_eq!(asset(&f, &f.token), first);
    assert_eq!(next_id(&f), 2);
}

#[test]
fn direct_call_without_controller_authorization_is_rejected() {
    let f = fixture();
    let guard = OutflowGuardClient::new(&f.env, &f.guard);
    assert_eq!(
        guard.try_request(&f.token, &f.recipient, &60),
        Err(Err(soroban_sdk::InvokeError::Abort))
    );
    assert_eq!(guard.pending(&1), None);
    assert_eq!(next_id(&f), 1);
    assert_eq!(asset(&f, &f.token).window.headroom(1000, 120, 10), Ok(10));
    let token = TokenClient::new(&f.env, &f.token);
    assert_eq!(token.balance(&f.guard), 100);
    assert_eq!(token.balance(&f.recipient), 0);
    assert!(
        f.env
            .events()
            .all()
            .filter_by_contract(&f.guard)
            .events()
            .is_empty()
    );
}

#[test]
fn rejects_nonpositive_self_recipient_unknown_token_and_insufficient_free_custody() {
    let f = fixture();
    request(&f, 60);
    let original = asset(&f, &f.token);
    let events = f.env.events().all().filter_by_contract(&f.guard);
    let guard = OutflowGuardClient::new(&f.env, &f.guard);
    let pending = guard.pending(&1);
    for amount in [0, -1, i128::MIN] {
        assert_rejected(&f, &f.token, &f.recipient, amount, GuardError::BadAmount);
    }
    assert_rejected(&f, &f.token, &f.guard, 1, GuardError::BadRecipient);
    assert_rejected(
        &f,
        &Address::generate(&f.env),
        &f.recipient,
        1,
        GuardError::UnknownToken,
    );
    // 90 on hand, of which 50 is already reserved.
    assert_rejected(
        &f,
        &f.token,
        &f.recipient,
        41,
        GuardError::InsufficientFreeBalance,
    );
    assert_eq!(f.env.events().all().filter_by_contract(&f.guard), events);
    assert_eq!(asset(&f, &f.token), original);
    assert_eq!(guard.pending(&1), pending);
    assert_eq!(guard.pending(&2), None);
    assert_eq!(next_id(&f), 2);
    let token = TokenClient::new(&f.env, &f.token);
    assert_eq!(token.balance(&f.guard), 90);
    assert_eq!(token.balance(&f.recipient), 10);
}

#[test]
fn rejects_a_33rd_same_token_queue_but_allows_a_payout_without_queueing() {
    let f = fixture_with_balance(1000);
    let guard = OutflowGuardClient::new(&f.env, &f.guard);
    assert_eq!(
        request(&f, 10),
        Withdrawal {
            paid: 10,
            queued: None
        }
    );
    for id in 1..=32 {
        assert_eq!(
            request(&f, 1),
            Withdrawal {
                paid: 0,
                queued: Some(id)
            }
        );
        assert_eq!(guard.pending(&id).unwrap().remaining, 1);
    }
    f.env.ledger().set_timestamp(1129);
    let full = asset(&f, &f.token);
    assert_eq!((full.reserved, full.pending_count), (32, 32));
    let before = f.env.events().all();
    // This could have paid 10 and queued 1; no part of it is applied.
    assert_rejected(&f, &f.token, &f.recipient, 11, GuardError::QueueFull);
    assert_eq!(f.env.events().all(), before);
    assert_eq!(asset(&f, &f.token), full);
    assert_eq!(guard.pending(&33), None);
    assert_eq!(next_id(&f), 33);
    let token = TokenClient::new(&f.env, &f.token);
    assert_eq!(token.balance(&f.guard), 990);
    assert_eq!(token.balance(&f.recipient), 10);
    assert_eq!(
        request(&f, 10),
        Withdrawal {
            paid: 10,
            queued: None
        }
    );
    assert_eq!(token.balance(&f.guard), 980);
    assert_eq!(token.balance(&f.recipient), 20);
    assert_eq!(next_id(&f), 33);
}

#[test]
fn ordinary_sac_missing_trustline_aborts_and_rolls_back_bookkeeping() {
    let f = fixture();
    let guard = OutflowGuardClient::new(&f.env, &f.guard);
    request(&f, 60);
    f.env.ledger().set_timestamp(1129);
    let existing = guard.pending(&1);
    let original = asset(&f, &f.token);
    let token = TokenClient::new(&f.env, &f.token);
    let no_trustline = Error::from_contract_error(13);
    let account_balance = token.try_balance(&f.guardian);
    assert_eq!(account_balance, Err(Ok(no_trustline)));
    let events = f.env.events().all();
    assert_eq!(
        controller(&f).try_request(&f.guard, &f.token, &f.guardian, &30),
        Err(Ok(no_trustline))
    );
    assert_eq!(f.env.events().all(), events);
    assert_eq!(token.balance(&f.guard), 90);
    assert_eq!(token.balance(&f.recipient), 10);
    assert_eq!(token.try_balance(&f.guardian), account_balance);
    assert_eq!(asset(&f, &f.token), original);
    assert_eq!(next_id(&f), 2);
    assert_eq!(guard.pending(&1), existing);
    assert_eq!(guard.pending(&2), None);
    assert_eq!(
        request(&f, 30),
        Withdrawal {
            paid: 10,
            queued: Some(2)
        }
    );
}

#[test]
fn checked_review_timestamp_and_queue_id_are_prevalidated() {
    let f = fixture();
    let token = TokenClient::new(&f.env, &f.token);
    f.env.ledger().set_timestamp(u64::MAX);
    assert_rejected(&f, &f.token, &f.recipient, 11, GuardError::Math);
    assert_eq!(next_id(&f), 1);
    f.env.ledger().set_timestamp(1000);
    f.env.as_contract(&f.guard, || {
        f.env
            .storage()
            .instance()
            .set(&StorageKey::NextId, &u64::MAX);
    });
    assert_rejected(&f, &f.token, &f.recipient, 11, GuardError::Math);
    assert_eq!(next_id(&f), u64::MAX);
    assert_eq!(asset(&f, &f.token).window.headroom(1000, 120, 10), Ok(10));
    assert_eq!(token.balance(&f.guard), 100);
    assert_eq!(token.balance(&f.recipient), 0);
    assert!(
        f.env
            .events()
            .all()
            .filter_by_contract(&f.guard)
            .events()
            .is_empty()
    );
}
