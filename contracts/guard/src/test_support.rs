use soroban_sdk::{
    Address, Env, IntoVal, contract, contractimpl,
    testutils::{Address as _, EnvTestConfig, Ledger, MockAuth, MockAuthInvoke},
    token::StellarAssetClient,
    vec,
};

use crate::{AssetPolicy, OutflowGuard, OutflowGuardArgs, OutflowGuardClient, Withdrawal};

#[contract]
pub(crate) struct Controller;

#[contractimpl]
impl Controller {
    pub fn request(
        env: Env,
        guard: Address,
        token: Address,
        recipient: Address,
        amount: i128,
    ) -> Withdrawal {
        // A direct invoker-contract call authorizes the controller without any mock.
        OutflowGuardClient::new(&env, &guard).request(&token, &recipient, &amount)
    }
}

pub(crate) struct Fixture {
    pub(crate) env: Env,
    pub(crate) guard: Address,
    pub(crate) controller: Address,
    pub(crate) guardian: Address,
    pub(crate) recipient: Address,
    pub(crate) token: Address,
    pub(crate) second_token: Address,
}

pub(crate) fn fixture() -> Fixture {
    fixture_with_balance(100)
}

pub(crate) fn fixture_with_balance(balance: i128) -> Fixture {
    let env = Env::new_with_config(EnvTestConfig {
        capture_snapshot_at_drop: false,
    });
    env.ledger().set_timestamp(1000);
    let controller = env.register(Controller, ());
    let admin = Address::generate(&env);
    let first_asset = env.register_stellar_asset_contract_v2(admin.clone());
    let second_asset = env.register_stellar_asset_contract_v2(admin.clone());
    let token = first_asset.address();
    let second_token = second_asset.address();
    // The second issuer is an existing ledger account with no trustline to the first asset.
    let guardian = second_asset.issuer().address();
    let recipient = Address::generate(&env);
    let policy = |token: &Address| AssetPolicy {
        token: token.clone(),
        cap: 10,
        window_secs: 120,
        review_secs: 120,
    };
    let guard = env.register(
        OutflowGuard,
        OutflowGuardArgs::__constructor(
            &controller,
            &guardian,
            &vec![&env, policy(&token), policy(&second_token)],
        ),
    );
    for (asset, funding) in [(&token, balance), (&second_token, 100)] {
        StellarAssetClient::new(&env, asset)
            .mock_auths(&[MockAuth {
                address: &admin,
                invoke: &MockAuthInvoke {
                    contract: asset,
                    fn_name: "mint",
                    args: (&guard, funding).into_val(&env),
                    sub_invokes: &[],
                },
            }])
            .mint(&guard, &funding);
    }
    env.set_auths(&[]);
    Fixture {
        env,
        guard,
        controller,
        guardian,
        recipient,
        token,
        second_token,
    }
}
