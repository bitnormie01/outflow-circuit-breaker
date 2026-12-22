//! The whole path through the real vault, guard and Stellar asset contract.
use guarded_vault::{GuardedVault, GuardedVaultClient, VaultError};
use outflow_guard::{AssetPolicy, OutflowGuard, OutflowGuardClient};
use soroban_sdk::{
    Address, Env, String,
    testutils::{Address as _, Ledger},
    token::{StellarAssetClient, TokenClient},
    vec,
};

struct World {
    env: Env,
    vault: GuardedVaultClient<'static>,
    guard: OutflowGuardClient<'static>,
    asset: TokenClient<'static>,
    admin: Address,
    guardian: Address,
    alice: Address,
}

/// A vault holding Alice's 100 units, capped at 10 per 120 s.
/// Authorization is mocked here; `withdrawal_needs_the_owners_authorization`
/// and the guard's own tests cover who may call what.
fn world() -> World {
    let env = Env::default();
    env.mock_all_auths_allowing_non_root_auth();
    env.ledger().set_timestamp(1000);
    let admin = Address::generate(&env);
    let guardian = Address::generate(&env);
    let alice = Address::generate(&env);
    let asset = env
        .register_stellar_asset_contract_v2(admin.clone())
        .address();
    let vault_id = env.register(
        GuardedVault,
        (
            admin.clone(),
            asset.clone(),
            String::from_str(&env, "Guarded Vault"),
            String::from_str(&env, "gVLT"),
        ),
    );
    let policy = AssetPolicy {
        token: asset.clone(),
        cap: 10,
        window_secs: 120,
        review_secs: 120,
    };
    let guard_id = env.register(
        OutflowGuard,
        (vault_id.clone(), guardian.clone(), vec![&env, policy]),
    );
    let vault = GuardedVaultClient::new(&env, &vault_id);
    vault.bind_guard(&guard_id);
    StellarAssetClient::new(&env, &asset).mint(&alice, &100);
    vault.deposit(&100, &alice, &alice, &alice);
    World {
        guard: OutflowGuardClient::new(&env, &guard_id),
        asset: TokenClient::new(&env, &asset),
        vault,
        env,
        admin,
        guardian,
        alice,
    }
}

impl World {
    fn withdraw(&self, amount: i128) {
        self.vault
            .withdraw(&amount, &self.alice, &self.alice, &self.alice);
    }
    /// Alice's claim on the vault, in assets.
    fn position(&self) -> i128 {
        self.vault.max_withdraw(&self.alice)
    }
    fn wallet(&self) -> i128 {
        self.asset.balance(&self.alice)
    }
}

#[test]
fn small_pays_large_queues_and_settles_after_the_delay() {
    let w = world();
    w.withdraw(10);
    assert_eq!((w.wallet(), w.position()), (10, 90));

    w.withdraw(10);
    assert_eq!((w.wallet(), w.position()), (10, 80), "queued, not paid");
    assert_eq!(w.guard.pending(&1).unwrap().remaining, 10);
    assert_eq!(w.vault.claim_owner(&1), Some(w.alice.clone()));
    assert!(w.guard.try_settle(&1).is_err(), "review delay");

    w.env.ledger().set_timestamp(1140);
    assert_eq!(w.guard.settle(&1), 10);
    assert_eq!((w.wallet(), w.position()), (20, 80));
}

#[test]
fn a_veto_gives_the_owner_the_shares_back() {
    let w = world();
    let shares = w.vault.balance(&w.alice);
    w.withdraw(50);
    assert_eq!((w.wallet(), w.position()), (10, 50));

    w.vault.veto(&1);
    assert_eq!((w.wallet(), w.position()), (10, 90));
    assert_eq!(w.vault.balance(&w.alice), shares - 10_000);
    assert_eq!(w.vault.total_assets(), 90);
    assert_eq!(w.asset.balance(&w.guard.address), 0);
    assert_eq!(w.guard.pending(&1), None);
    assert_eq!(w.vault.claim_owner(&1), None);
}

#[test]
fn a_cancel_made_on_the_guard_can_be_restored_by_anyone_once() {
    let w = world();
    w.withdraw(50);
    assert!(w.vault.try_restore(&1).is_err(), "still queued");
    w.guard.cancel(&1);
    w.env.set_auths(&[]);
    assert_eq!(w.vault.restore(&1), 40_000);
    assert_eq!(w.position(), 90);
    assert_eq!(
        w.vault.try_restore(&1),
        Err(Ok(VaultError::NothingToReclaim))
    );
}

#[test]
fn redeem_goes_through_the_same_cap() {
    let w = world();
    let all = w.vault.balance(&w.alice);
    assert_eq!(w.vault.redeem(&all, &w.alice, &w.alice, &w.alice), 100);
    assert_eq!((w.wallet(), w.vault.balance(&w.alice)), (10, 0));
    assert_eq!(w.guard.pending(&1).unwrap().remaining, 90);
}

#[test]
fn withdrawal_needs_the_owners_authorization() {
    let w = world();
    w.env.set_auths(&[]);
    assert!(
        w.vault
            .try_withdraw(&1, &w.guardian, &w.alice, &w.alice)
            .is_err()
    );
    assert!(w.vault.try_veto(&1).is_err());
    assert_eq!(w.position(), 100);
}

#[test]
fn a_guard_cannot_be_replaced() {
    let w = world();
    assert_eq!(
        w.vault.try_bind_guard(&w.guard.address),
        Err(Ok(VaultError::AlreadyBound))
    );
    assert_ne!(w.admin, w.guardian);
}
