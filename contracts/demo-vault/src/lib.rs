#![cfg_attr(not(test), no_std)]

use soroban_sdk::{
    Address, Env, Error, contract, contractclient, contracterror, contractimpl, contracttype,
};

/// The guard's withdrawal result on the wire. Keep this in sync with the guard's ABI.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Withdrawal {
    pub paid: i128,
    pub queued: Option<u64>,
}

// Generate only a cross-contract client; linking the guard crate would also
// link its Wasm entry points, including its constructor.
#[contractclient(name = "OutflowGuardClient")]
#[allow(dead_code, reason = "Only the generated ABI client is used")]
trait GuardInterface {
    fn controller(env: Env) -> Address;
    fn guardian(env: Env) -> Address;
    fn request(
        env: Env,
        token: Address,
        recipient: Address,
        amount: i128,
    ) -> Result<Withdrawal, Error>;
}

#[contracterror]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum VaultError {
    Unbound = 1,
    AlreadyBound = 2,
    WrongGuard = 3,
    GuardianIsOperator = 4,
}

#[contracttype]
enum StorageKey {
    Operator,
    Guard,
}

#[contract]
pub struct DemoVault;

#[contractimpl]
impl DemoVault {
    pub fn __constructor(env: Env, operator: Address) {
        env.storage()
            .instance()
            .set(&StorageKey::Operator, &operator);
    }

    pub fn bind_guard(env: Env, guard: Address) -> Result<(), VaultError> {
        let operator = operator(&env);
        operator.require_auth();

        let instance = env.storage().instance();
        if instance.has(&StorageKey::Guard) {
            return Err(VaultError::AlreadyBound);
        }

        // The operator chooses the deployed guard; these reads verify its roles,
        // not the identity of the deployed code or who controls either account.
        let candidate = OutflowGuardClient::new(&env, &guard);
        if candidate.controller() != env.current_contract_address() {
            return Err(VaultError::WrongGuard);
        }
        if candidate.guardian() == operator {
            return Err(VaultError::GuardianIsOperator);
        }

        instance.set(&StorageKey::Guard, &guard);
        Ok(())
    }

    pub fn withdraw(
        env: Env,
        token: Address,
        recipient: Address,
        amount: i128,
    ) -> Result<Withdrawal, VaultError> {
        operator(&env).require_auth();
        let guard: Address = env
            .storage()
            .instance()
            .get(&StorageKey::Guard)
            .ok_or(VaultError::Unbound)?;

        // The vault is the direct invoker; the guard holds and pays all funds.
        // A guard rejection aborts this withdrawal without remapping the error.
        Ok(OutflowGuardClient::new(&env, &guard).request(&token, &recipient, &amount))
    }
}

fn operator(env: &Env) -> Address {
    env.storage()
        .instance()
        .get(&StorageKey::Operator)
        .expect("missing vault operator")
}
