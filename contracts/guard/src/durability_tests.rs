use soroban_sdk::{
    Address, Env, Error, IntoVal, TryFromVal, Val,
    testutils::{Events, Ledger},
    token::TokenClient,
    xdr::{ScAddress, ScVal},
};

use crate::{
    GuardError, OutflowGuardClient, Pending, Withdrawal,
    state::{AssetState, StorageKey},
    test_support::{ControllerClient, Fixture, fixture},
};

fn request(f: &Fixture, amount: i128) -> Withdrawal {
    ControllerClient::new(&f.env, &f.controller).request(&f.guard, &f.token, &f.recipient, &amount)
}

fn footprint(env: &Env, guard: &Address, token: &Address) -> (Option<AssetState>, Pending, u64) {
    env.as_contract(guard, || {
        let storage = env.storage();
        (
            storage.persistent().get(&StorageKey::Asset(token.clone())),
            storage.persistent().get(&StorageKey::Queue(1)).unwrap(),
            storage.instance().get(&StorageKey::NextId).unwrap(),
        )
    })
}

fn original_accounting(f: &Fixture) -> (AssetState, Pending) {
    assert_eq!(f.env.ledger().timestamp(), 1000);
    assert_eq!(
        request(f, 60),
        Withdrawal {
            paid: 10,
            queued: Some(1),
        }
    );
    f.env.ledger().set_timestamp(1001);

    let (asset, pending, next_id) = footprint(&f.env, &f.guard, &f.token);
    let asset = asset.unwrap();
    assert_eq!((asset.reserved, asset.pending_count, next_id), (50, 1, 2));
    assert_eq!(asset.window.headroom(1001, 120, 10), Ok(0));
    assert_eq!(
        pending,
        Pending {
            id: 1,
            token: f.token.clone(),
            recipient: f.recipient.clone(),
            remaining: 50,
            ready_at: 1120,
        }
    );
    (asset, pending)
}

#[test]
fn missing_known_asset_fails_closed_and_exact_host_fixture_values_preserve_accounting() {
    let f = fixture();
    let (saved_asset, saved_pending) = original_accounting(&f);
    let guard = OutflowGuardClient::new(&f.env, &f.guard);
    let token = TokenClient::new(&f.env, &f.token);
    let balances = || (token.balance(&f.guard), token.balance(&f.recipient));
    assert_eq!(balances(), (90, 10));

    // Stage one missing known key in the local host. This does not model network archival.
    let asset_key = StorageKey::Asset(f.token.clone());
    let queue_key = StorageKey::Queue(saved_pending.id);
    f.env.as_contract(&f.guard, || {
        f.env.storage().persistent().remove(&asset_key);
    });
    assert_eq!(
        ControllerClient::new(&f.env, &f.controller).try_request(
            &f.guard,
            &f.token,
            &f.recipient,
            &1,
        ),
        Err(Ok(Error::from_contract_error(GuardError::Invariant as u32)))
    );
    assert!(f.env.events().all().events().is_empty());
    assert_eq!(balances(), (90, 10));
    assert_eq!(
        footprint(&f.env, &f.guard, &f.token),
        (None, saved_pending.clone(), 2)
    );
    assert_eq!(guard.pending(&2), None);

    // Reinstall the actual stored values, including the original rolling debits and queue entry.
    f.env.as_contract(&f.guard, || {
        let storage = f.env.storage().persistent();
        storage.set(&asset_key, &saved_asset);
        storage.set(&queue_key, &saved_pending);
    });
    assert_eq!(
        footprint(&f.env, &f.guard, &f.token),
        (Some(saved_asset.clone()), saved_pending.clone(), 2)
    );
    assert_eq!(
        request(&f, 1),
        Withdrawal {
            paid: 0,
            queued: Some(2),
        }
    );
    assert_eq!(
        guard.pending(&2),
        Some(Pending {
            id: 2,
            token: f.token.clone(),
            recipient: f.recipient.clone(),
            remaining: 1,
            ready_at: 1121,
        })
    );
    assert_eq!(guard.pending(&1), Some(saved_pending.clone()));
    let (asset, pending, next_id) = footprint(&f.env, &f.guard, &f.token);
    let asset = asset.unwrap();
    assert_eq!((asset.reserved, asset.pending_count, next_id), (51, 2, 3));
    assert_eq!(asset.window, saved_asset.window);
    assert_eq!(pending, saved_pending);
    assert_eq!(balances(), (90, 10));
}

fn canonical(env: &Env, value: impl IntoVal<Env, Val>) -> ScVal {
    ScVal::try_from_val(env, &value.into_val(env)).unwrap()
}

#[test]
fn ledger_snapshot_reload_preserves_values_while_old_rolling_debits_expire() {
    let f = fixture();
    let (saved_asset, saved_pending) = original_accounting(&f);
    let expected_asset = canonical(&f.env, &saved_asset);
    let expected_pending = canonical(&f.env, &saved_pending);

    // Reload the ledger without running a constructor. This checks local snapshot identity,
    // not archival; advancing close time below does not advance storage TTL ledgers.
    let env = Env::from_ledger_snapshot(f.env.to_ledger_snapshot());
    let reload_address =
        |address: &Address| Address::try_from_val(&env, &ScAddress::from(address)).unwrap();
    let guard = reload_address(&f.guard);
    let token = reload_address(&f.token);
    let ledger = env.ledger();
    let sequence = ledger.sequence();
    assert_eq!(ledger.timestamp(), 1001);

    for (time, headroom) in [(1001, 0), (1128, 0), (1129, 10)] {
        ledger.set_timestamp(time);
        let (asset, pending, next_id) = footprint(&env, &guard, &token);
        let asset = asset.unwrap();
        // Canonical values compare across hosts; SDK object handles do not.
        assert_eq!(canonical(&env, &asset), expected_asset);
        assert_eq!(canonical(&env, &pending), expected_pending);
        assert_eq!(next_id, 2);
        assert_eq!(
            asset.window.headroom(ledger.timestamp(), 120, 10),
            Ok(headroom)
        );
    }
    assert_eq!(ledger.sequence(), sequence);
}
