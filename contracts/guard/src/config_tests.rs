use std::panic::{AssertUnwindSafe, catch_unwind};

use soroban_sdk::{
    Address, Env, Vec, contract,
    testutils::{Address as _, EnvTestConfig},
    vec,
};

use crate::{
    AssetPolicy, GuardError, OutflowGuard, OutflowGuardArgs, OutflowGuardClient, Pending,
    state::{self, AssetState, Config, StorageKey},
    window::Window,
};

#[contract]
struct ControllerFixture;

struct Fixture {
    env: Env,
    controller: Address,
    guardian: Address,
    policy: AssetPolicy,
}

impl Fixture {
    fn new() -> Self {
        let env = Env::new_with_config(EnvTestConfig {
            capture_snapshot_at_drop: false,
        });
        let controller = env.register(ControllerFixture, ());
        let sac = env.register_stellar_asset_contract_v2(Address::generate(&env));
        Self {
            env,
            controller,
            guardian: sac.issuer().address(),
            policy: AssetPolicy {
                token: sac.address(),
                cap: 10,
                window_secs: 120,
                review_secs: 120,
            },
        }
    }

    fn another_policy(&self) -> AssetPolicy {
        AssetPolicy {
            token: self
                .env
                .register_stellar_asset_contract_v2(Address::generate(&self.env))
                .address(),
            ..self.policy.clone()
        }
    }

    fn register(&self, policies: &Vec<AssetPolicy>) -> Address {
        self.env.register(
            OutflowGuard,
            OutflowGuardArgs::__constructor(&self.controller, &self.guardian, policies),
        )
    }

    fn assert_bad_config(&self, label: &str, guardian: &Address, policies: &Vec<AssetPolicy>) {
        let id = Address::generate(&self.env);
        let result = catch_unwind(AssertUnwindSafe(|| {
            self.env.register_at(
                &id,
                OutflowGuard,
                OutflowGuardArgs::__constructor(&self.controller, guardian, policies),
            )
        }));
        // SDK registration panics on constructor failure and the host masks the contract
        // error as InvalidAction. Check its diagnostic payload for the actual BadConfig.
        let failure = result.expect_err(label);
        let diagnostic = failure
            .downcast_ref::<std::string::String>()
            .map(std::string::String::as_str)
            .or_else(|| failure.downcast_ref::<&str>().copied())
            .expect("registration panic should contain a diagnostic");
        assert!(
            diagnostic.contains("constructor invocation has failed with error"),
            "{label}: {diagnostic}"
        );
        assert!(
            diagnostic.contains("Error(Contract, #1)"),
            "{label}: {diagnostic}"
        );
        assert!(
            !id.exists(),
            "{label}: failed registration left a contract behind"
        );
    }
}

#[test]
fn records_immutable_roles_and_starts_without_a_pending_entry() {
    let f = Fixture::new();
    let policies = vec![&f.env, f.policy.clone()];
    let id = f.register(&policies);
    let client = OutflowGuardClient::new(&f.env, &id);
    assert_eq!(client.controller(), f.controller);
    assert_eq!(client.guardian(), f.guardian);
    assert_eq!(client.pending(&1), None);
    assert!(f.env.auths().is_empty());
    f.env.as_contract(&id, || {
        let storage = f.env.storage();
        let instance = storage.instance();
        let config: Config = instance.get(&StorageKey::Config).unwrap();
        assert_eq!(config.controller, f.controller);
        assert_eq!(config.guardian, f.guardian);
        assert_eq!(config.policies, policies);
        assert_eq!(instance.get::<_, u64>(&StorageKey::NextId), Some(1));
        assert!(!storage.persistent().has(&StorageKey::Queue(1)));
    });
}

#[test]
fn initializes_each_asset_in_persistent_storage_at_inclusive_policy_limits() {
    let f = Fixture::new();
    let mut policies = vec![&f.env, f.policy.clone()];
    for n in 1..8 {
        policies.push_back(if n == 1 {
            AssetPolicy {
                cap: 1,
                window_secs: 12,
                review_secs: 12,
                ..f.another_policy()
            }
        } else {
            AssetPolicy {
                cap: i128::MAX,
                window_secs: 86_400,
                review_secs: 604_800,
                ..f.another_policy()
            }
        });
    }
    let id = f.register(&policies);
    f.env.as_contract(&id, || {
        let storage = f.env.storage();
        for policy in policies {
            let key = StorageKey::Asset(policy.token.clone());
            let asset: AssetState = storage.persistent().get(&key).unwrap();
            assert!(!storage.instance().has(&key));
            assert_eq!(asset.reserved, 0);
            assert_eq!(asset.pending_count, 0);
            assert_eq!(asset.window, Window::new(&f.env));
            assert_eq!(
                asset.window.headroom(0, policy.window_secs, policy.cap),
                Ok(policy.cap)
            );
        }
    });
}

#[test]
fn rejects_equal_roles_and_invalid_allowlists() {
    let f = Fixture::new();
    let one = vec![&f.env, f.policy.clone()];
    f.assert_bad_config("equal roles", &f.controller, &one);
    f.assert_bad_config("empty allowlist", &f.guardian, &Vec::new(&f.env));

    let duplicates = vec![
        &f.env,
        f.policy.clone(),
        f.another_policy(),
        f.policy.clone(),
    ];
    f.assert_bad_config("duplicate token", &f.guardian, &duplicates);

    let mut nine = one;
    for _ in 1..9 {
        nine.push_back(f.another_policy());
    }
    f.assert_bad_config("more than eight distinct tokens", &f.guardian, &nine);
}

#[test]
fn rejects_invalid_cap_window_and_review_bounds() {
    let f = Fixture::new();
    for (label, cap, window_secs, review_secs) in [
        ("zero cap", 0, 120, 120),
        ("negative cap", -1, 120, 120),
        ("zero window", 10, 0, 120),
        ("window below minimum", 10, 11, 120),
        ("window not divisible by twelve", 10, 121, 121),
        ("window above maximum", 10, 86_412, 86_412),
        ("review shorter than window", 10, 120, 119),
        ("review above maximum", 10, 120, 604_801),
    ] {
        let invalid = AssetPolicy {
            cap,
            window_secs,
            review_secs,
            ..f.policy.clone()
        };
        f.assert_bad_config(label, &f.guardian, &vec![&f.env, invalid]);
    }
}

#[test]
fn reads_pending_from_persistent_storage_without_recreating_a_terminal_id() {
    let f = Fixture::new();
    let id = f.register(&vec![&f.env, f.policy.clone()]);
    let client = OutflowGuardClient::new(&f.env, &id);
    let record = Pending {
        id: 1,
        token: f.policy.token.clone(),
        recipient: Address::generate(&f.env),
        remaining: 50,
        ready_at: 1120,
    };
    let key = StorageKey::Queue(record.id);
    f.env.as_contract(&id, || {
        state::save_pending(&f.env, &record);
        assert_eq!(f.env.storage().persistent().get(&key), Some(record.clone()));
        assert!(!f.env.storage().instance().has(&key));
    });
    assert_eq!(client.pending(&record.id), Some(record.clone()));
    f.env
        .as_contract(&id, || f.env.storage().persistent().remove(&key));
    assert_eq!(client.pending(&record.id), None);
    f.env
        .as_contract(&id, || assert!(!f.env.storage().persistent().has(&key)));
}

#[test]
fn rejects_unknown_asset_and_fails_closed_for_missing_configured_asset_state() {
    let f = Fixture::new();
    let unlisted = f.another_policy();
    let id = f.register(&vec![&f.env, f.policy.clone()]);
    f.env.as_contract(&id, || {
        assert!(matches!(
            state::load_asset(&f.env, &unlisted.token),
            Err(GuardError::UnknownToken)
        ));
        let key = StorageKey::Asset(f.policy.token.clone());
        f.env.storage().persistent().remove(&key);
        assert!(matches!(
            state::load_asset(&f.env, &f.policy.token),
            Err(GuardError::Invariant)
        ));
        assert!(!f.env.storage().persistent().has(&key));
    });
}

#[test]
fn preserves_stable_error_numbers() {
    use GuardError::*;
    for (index, error) in [
        BadConfig,
        BadAmount,
        UnknownToken,
        InsufficientFreeBalance,
        QueueFull,
        QueueNotFound,
        TooEarly,
        NoHeadroom,
        Math,
        Invariant,
        ClockRegressed,
        BadRecipient,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(error as usize, index + 1);
    }
}
