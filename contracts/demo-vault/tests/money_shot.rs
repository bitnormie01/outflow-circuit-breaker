use demo_vault::{DemoVault, DemoVaultArgs, DemoVaultClient, VaultError, Withdrawal};
use outflow_guard::{
    AssetPolicy, GuardError, OutflowGuard, OutflowGuardArgs, OutflowGuardClient, Pending,
};
use soroban_sdk::{
    Address, Env, Error, IntoVal, InvokeError, Map, String, Symbol, TryFromVal, Val, Vec, map,
    symbol_short,
    testutils::{Address as _, EnvTestConfig, Events, Ledger, MockAuth, MockAuthInvoke},
    token::{StellarAssetClient, TokenClient},
    vec,
    xdr::{SorobanAuthorizationEntry, SorobanCredentials},
};

const START: u64 = 1000;
const WINDOW: u64 = 120;

fn as_source<T>(
    env: &Env,
    source: &Address,
    contract: &Address,
    function: &str,
    args: Vec<Val>,
    call: impl FnOnce() -> T,
) -> T {
    // The SDK's synthetic source accounts need no signatures or keys. Authorize
    // exactly one root invocation; the real contracts must authorize their own subcalls.
    let host = env.host();
    let previous = host.source_account_address().unwrap().map(|source| {
        Address::try_from_val(env, &Val::from(source))
            .unwrap()
            .try_into()
            .unwrap()
    });
    host.set_source_account(source.try_into().unwrap()).unwrap();
    env.set_auths(&[SorobanAuthorizationEntry {
        credentials: SorobanCredentials::SourceAccount,
        root_invocation: MockAuthInvoke {
            contract,
            fn_name: function,
            args,
            sub_invokes: &[],
        }
        .into(),
    }]);
    let result = call();
    env.set_auths(&[]);
    match previous {
        Some(account) => host.set_source_account(account).unwrap(),
        None => host.remove_source_account().unwrap(),
    }
    result
}

fn register_guard(env: &Env, controller: &Address, guardian: &Address, token: &Address) -> Address {
    env.register(
        OutflowGuard,
        OutflowGuardArgs::__constructor(
            controller,
            guardian,
            &vec![
                env,
                AssetPolicy {
                    token: token.clone(),
                    cap: 10,
                    window_secs: WINDOW,
                    review_secs: WINDOW,
                },
            ],
        ),
    )
}

struct Fixture {
    env: Env,
    vault: Address,
    guard: Address,
    operator: Address,
    guardian: Address,
    token: Address,
    token_name: String,
    recipient: Address,
}

impl Fixture {
    fn new() -> Self {
        let env = Env::new_with_config(EnvTestConfig {
            capture_snapshot_at_drop: false,
        });
        env.ledger().set_timestamp(START);
        let admin = Address::generate(&env);
        // Issuer accounts for two unused synthetic assets give us distinct ledger
        // accounts separate from both the demo SAC's issuer and mint administrator.
        let test_account = || {
            env.register_stellar_asset_contract_v2(admin.clone())
                .issuer()
                .address()
        };
        let operator = test_account();
        let guardian = test_account();
        assert_ne!(operator, guardian);

        let vault = env.register(DemoVault, DemoVaultArgs::__constructor(&operator));
        let token = env
            .register_stellar_asset_contract_v2(admin.clone())
            .address();
        let guard = register_guard(&env, &vault, &guardian, &token);
        let recipient = Address::generate(&env);
        StellarAssetClient::new(&env, &token)
            .mock_auths(&[MockAuth {
                address: &admin,
                invoke: &MockAuthInvoke {
                    contract: &token,
                    fn_name: "mint",
                    args: (&guard, 100_i128).into_val(&env),
                    sub_invokes: &[],
                },
            }])
            .mint(&guard, &100);
        env.set_auths(&[]);
        let token_name = TokenClient::new(&env, &token).name();
        Self {
            env,
            vault,
            guard,
            operator,
            guardian,
            token,
            token_name,
            recipient,
        }
    }

    fn vault(&self) -> DemoVaultClient<'_> {
        DemoVaultClient::new(&self.env, &self.vault)
    }

    fn guard(&self) -> OutflowGuardClient<'_> {
        OutflowGuardClient::new(&self.env, &self.guard)
    }

    fn bind_as(
        &self,
        account: &Address,
        guard: &Address,
    ) -> Result<(), Result<VaultError, InvokeError>> {
        as_source(
            &self.env,
            account,
            &self.vault,
            "bind_guard",
            (guard,).into_val(&self.env),
            || {
                self.vault()
                    .try_bind_guard(guard)
                    .map(|result| result.unwrap())
            },
        )
    }

    fn withdraw_as(
        &self,
        account: &Address,
        amount: i128,
    ) -> Result<Withdrawal, Result<VaultError, InvokeError>> {
        as_source(
            &self.env,
            account,
            &self.vault,
            "withdraw",
            (&self.token, &self.recipient, amount).into_val(&self.env),
            || {
                self.vault()
                    .try_withdraw(&self.token, &self.recipient, &amount)
                    .map(|result| result.unwrap())
            },
        )
    }

    fn cancel_as(
        &self,
        account: &Address,
        id: u64,
    ) -> Result<i128, Result<GuardError, InvokeError>> {
        as_source(
            &self.env,
            account,
            &self.guard,
            "cancel",
            (id,).into_val(&self.env),
            || self.guard().try_cancel(&id).map(|result| result.unwrap()),
        )
    }

    fn assert_state(&self, guard_balance: i128, recipient_balance: i128, pending: Option<Pending>) {
        let token = TokenClient::new(&self.env, &self.token);
        assert_eq!(token.balance(&self.guard), guard_balance);
        assert_eq!(token.balance(&self.recipient), recipient_balance);
        assert_eq!(token.balance(&self.vault), 0);
        assert_eq!(self.guard().pending(&1), pending);
    }

    fn pending(&self, now: u64) -> Pending {
        Pending {
            id: 1,
            token: self.token.clone(),
            recipient: self.recipient.clone(),
            remaining: 50,
            ready_at: now + WINDOW,
        }
    }

    fn guard_event(&self, topic: Symbol, data: Map<Symbol, Val>) -> (Address, Vec<Val>, Val) {
        (
            self.guard.clone(),
            vec![&self.env, topic.into_val(&self.env)],
            data.into_val(&self.env),
        )
    }

    fn paid(&self) -> (Address, Vec<Val>, Val) {
        self.guard_event(
            symbol_short!("paid"),
            map![
                &self.env,
                (symbol_short!("token"), self.token.into_val(&self.env)),
                (
                    symbol_short!("recipient"),
                    self.recipient.into_val(&self.env)
                ),
                (symbol_short!("amount"), 10_i128.into_val(&self.env)),
            ],
        )
    }

    fn queued(&self, now: u64) -> (Address, Vec<Val>, Val) {
        self.guard_event(
            symbol_short!("queued"),
            map![
                &self.env,
                (symbol_short!("id"), 1_u64.into_val(&self.env)),
                (symbol_short!("token"), self.token.into_val(&self.env)),
                (
                    symbol_short!("recipient"),
                    self.recipient.into_val(&self.env)
                ),
                (symbol_short!("remaining"), 50_i128.into_val(&self.env)),
                (
                    symbol_short!("ready_at"),
                    (now + WINDOW).into_val(&self.env)
                ),
            ],
        )
    }

    fn cancelled(&self) -> (Address, Vec<Val>, Val) {
        self.guard_event(
            symbol_short!("cancelled"),
            map![
                &self.env,
                (symbol_short!("id"), 1_u64.into_val(&self.env)),
                (symbol_short!("token"), self.token.into_val(&self.env)),
                (symbol_short!("released"), 50_i128.into_val(&self.env)),
            ],
        )
    }

    fn sac_transfer(&self) -> (Address, Vec<Val>, Val) {
        (
            self.token.clone(),
            vec![
                &self.env,
                symbol_short!("transfer").into_val(&self.env),
                self.guard.into_val(&self.env),
                self.recipient.into_val(&self.env),
                self.token_name.into_val(&self.env),
            ],
            10_i128.into_val(&self.env),
        )
    }
}

#[test]
fn binding_and_withdrawal_enforce_roles_and_keep_guard_failures_atomic() {
    let f = Fixture::new();
    assert_eq!(f.withdraw_as(&f.operator, 60), Err(Ok(VaultError::Unbound)),);
    assert_eq!(
        f.vault().try_bind_guard(&f.guard),
        Err(Err(InvokeError::Abort))
    );
    assert_eq!(
        f.bind_as(&f.guardian, &f.guard),
        Err(Err(InvokeError::Abort))
    );

    let other_vault = f
        .env
        .register(DemoVault, DemoVaultArgs::__constructor(&f.operator));
    let wrong_controller = register_guard(&f.env, &other_vault, &f.guardian, &f.token);
    assert_eq!(
        f.bind_as(&f.operator, &wrong_controller),
        Err(Ok(VaultError::WrongGuard))
    );
    let same_guardian = register_guard(&f.env, &f.vault, &f.operator, &f.token);
    assert_eq!(
        f.bind_as(&f.operator, &same_guardian),
        Err(Ok(VaultError::GuardianIsOperator))
    );
    assert_eq!(f.withdraw_as(&f.operator, 60), Err(Ok(VaultError::Unbound)),);
    assert!(f.env.events().all().events().is_empty());
    f.assert_state(100, 0, None);

    assert_eq!(f.guard().controller(), f.vault);
    assert_eq!(f.guard().guardian(), f.guardian);
    assert_eq!(f.bind_as(&f.operator, &f.guard), Ok(()));
    let replacement = register_guard(&f.env, &f.vault, &f.guardian, &f.token);
    assert_eq!(
        f.bind_as(&f.operator, &replacement),
        Err(Ok(VaultError::AlreadyBound))
    );
    assert_eq!(
        f.vault().try_withdraw(&f.token, &f.recipient, &60),
        Err(Err(InvokeError::Abort)),
    );
    assert_eq!(f.withdraw_as(&f.guardian, 60), Err(Err(InvokeError::Abort)));
    assert!(f.env.events().all().events().is_empty());
    f.assert_state(100, 0, None);

    assert_eq!(
        f.withdraw_as(&f.operator, 60),
        Ok(Withdrawal {
            paid: 10,
            queued: Some(1)
        })
    );
    f.assert_state(90, 10, Some(f.pending(START)));
    // Only 40 of the 90 on hand is free. Observe the guard's raw error because
    // the guard and vault define separate typed errors with overlapping numbers.
    let args: Vec<Val> = (&f.token, &f.recipient, 41_i128).into_val(&f.env);
    let rejected = as_source(
        &f.env,
        &f.operator,
        &f.vault,
        "withdraw",
        args.clone(),
        || {
            f.env.try_invoke_contract::<Withdrawal, Error>(
                &f.vault,
                &symbol_short!("withdraw"),
                args,
            )
        },
    );
    assert_eq!(
        rejected,
        Err(Ok(Error::from_contract_error(
            GuardError::InsufficientFreeBalance as u32
        ))),
    );
    assert!(f.env.events().all().events().is_empty());
    f.assert_state(90, 10, Some(f.pending(START)));
    assert_eq!(f.guard().pending(&2), None);
    println!(
        "local authorization: one operator bind; original guard paid 10 and queued id=1; request exceeding free custody preserved balances and pending"
    );
}

#[test]
fn one_oversized_request_pays_the_cap_and_guardian_cancels_the_rest() {
    let f = Fixture::new();
    assert_eq!(f.bind_as(&f.operator, &f.guard), Ok(()));
    f.assert_state(100, 0, None);
    assert_eq!(
        f.withdraw_as(&f.operator, 60),
        Ok(Withdrawal {
            paid: 10,
            queued: Some(1)
        })
    );
    assert_eq!(
        f.env.events().all(),
        vec![&f.env, f.sac_transfer(), f.paid(), f.queued(START)]
    );
    f.assert_state(90, 10, Some(f.pending(START)));
    println!(
        "local single request: requested=60 paid=10 queued=50 id=1; events=sac.transfer,guard.paid,guard.queued"
    );

    assert_eq!(f.cancel_as(&f.operator, 1), Err(Err(InvokeError::Abort)));
    assert!(f.env.events().all().events().is_empty());
    f.assert_state(90, 10, Some(f.pending(START)));

    assert_eq!(f.cancel_as(&f.guardian, 1), Ok(50));
    assert_eq!(f.env.events().all(), vec![&f.env, f.cancelled()]);
    f.assert_state(90, 10, None);
    println!(
        "local single cancellation: released=50 id=1 event=guard.cancelled; guard=90 recipient_delta=+10 pending=None"
    );
    assert_eq!(f.guard().try_settle(&1), Err(Ok(GuardError::QueueNotFound)));
    assert!(f.env.events().all().events().is_empty());
    f.assert_state(90, 10, None);
}

#[test]
fn three_call_local_rehearsal_records_payout_queue_and_cancellation_separately() {
    let f = Fixture::new();
    assert_eq!(f.bind_as(&f.operator, &f.guard), Ok(()));
    f.assert_state(100, 0, None);

    assert_eq!(
        f.withdraw_as(&f.operator, 10),
        Ok(Withdrawal {
            paid: 10,
            queued: None
        })
    );
    assert_eq!(
        f.env.events().all(),
        vec![&f.env, f.sac_transfer(), f.paid()]
    );
    f.assert_state(90, 10, None);
    println!(
        "local receipt 1/3: request=10 paid=10; events=sac.transfer,guard.paid; guard=90 recipient_delta=+10"
    );

    f.env.ledger().set_timestamp(START + 1);
    assert_eq!(
        f.withdraw_as(&f.operator, 50),
        Ok(Withdrawal {
            paid: 0,
            queued: Some(1)
        })
    );
    assert_eq!(f.env.events().all(), vec![&f.env, f.queued(START + 1)]);
    f.assert_state(90, 10, Some(f.pending(START + 1)));
    println!(
        "local receipt 2/3: request=50 paid=0 queued=50 id=1 ready_at=1121; event=guard.queued"
    );

    f.env.ledger().set_timestamp(START + 2);
    assert_eq!(f.cancel_as(&f.guardian, 1), Ok(50));
    assert_eq!(f.env.events().all(), vec![&f.env, f.cancelled()]);
    f.assert_state(90, 10, None);
    println!(
        "local receipt 3/3: released=50 id=1; event=guard.cancelled; guard=90 recipient_delta=+10 pending=None"
    );
}
