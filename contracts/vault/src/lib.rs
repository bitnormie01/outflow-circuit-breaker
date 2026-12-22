//! A SEP-56 tokenized vault (OpenZeppelin `FungibleVault`) whose withdrawals leave
//! through an outflow guard.
//!
//! `withdraw` and `redeem` burn shares as usual, but send the assets to the guard
//! in the same transaction and ask it to pay the receiver. The guard pays what the
//! rolling cap allows and queues the rest. If the guardian cancels a queued entry,
//! the amount returns to the vault and the owner gets shares for it again.
#![no_std]

use soroban_sdk::{
    Address, Env, Error, MuxedAddress, String, Vec, contract, contractclient, contracterror,
    contractevent, contractimpl, contracttype, panic_with_error,
};
use stellar_tokens::{
    fungible::{Base, Compose, FungibleToken, total_supply, total_supply::FungibleTotalSupply},
    vault::{FungibleVault, Vault, VaultTokenError, emit_withdraw},
};

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Withdrawal {
    pub paid: i128,
    pub queued: Option<u64>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Returnable {
    pub token: Address,
    pub amount: i128,
}

// A cross-contract client only; linking the guard crate would also link its
// Wasm entry points. Keep in sync with the guard's interface.
#[contractclient(name = "OutflowGuardClient")]
#[allow(dead_code, reason = "Only the generated client is used")]
trait GuardInterface {
    fn controller(env: Env) -> Address;
    fn guardian(env: Env) -> Address;
    fn next_id(env: Env) -> Result<u64, Error>;
    fn headroom(env: Env, token: Address) -> Result<i128, Error>;
    fn request(
        env: Env,
        token: Address,
        recipient: Address,
        amount: i128,
    ) -> Result<Withdrawal, Error>;
    fn cancel(env: Env, id: u64) -> Result<i128, Error>;
    fn returnable(env: Env, id: u64) -> Option<Returnable>;
    fn reclaim(env: Env, id: u64) -> Result<i128, Error>;
}

#[contracterror]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum VaultError {
    Unbound = 1,
    AlreadyBound = 2,
    WrongGuard = 3,
    GuardianIsAdmin = 4,
    NothingToReclaim = 5,
}

#[contracttype]
enum StorageKey {
    Admin,
    Guard,
    /// Owner of the shares behind a queued entry.
    Claim(u64),
}

#[contractevent(topics = ["restored"])]
pub struct Restored {
    pub id: u64,
    pub owner: Address,
    pub assets: i128,
    pub shares: i128,
}

const DAY_IN_LEDGERS: u32 = 17_280;
const TTL_EXTEND_TO: u32 = 120 * DAY_IN_LEDGERS;
const TTL_THRESHOLD: u32 = 90 * DAY_IN_LEDGERS;

#[contract]
pub struct GuardedVault;

#[contractimpl]
impl GuardedVault {
    pub fn __constructor(env: Env, admin: Address, asset: Address, name: String, symbol: String) {
        env.storage().instance().set(&StorageKey::Admin, &admin);
        Vault::set_asset(&env, asset);
        // Virtual shares make the first-depositor inflation attack unprofitable.
        Vault::set_decimals_offset(&env, 3);
        Base::set_metadata(&env, Vault::decimals(&env), name, symbol);
        bump_instance(&env);
    }

    /// One-time link to the guard, which must name this vault as its controller.
    pub fn bind_guard(env: Env, guard: Address) -> Result<(), VaultError> {
        let admin: Address = env
            .storage()
            .instance()
            .get(&StorageKey::Admin)
            .ok_or(VaultError::Unbound)?;
        admin.require_auth();
        if env.storage().instance().has(&StorageKey::Guard) {
            return Err(VaultError::AlreadyBound);
        }
        let candidate = OutflowGuardClient::new(&env, &guard);
        if candidate.controller() != env.current_contract_address() {
            return Err(VaultError::WrongGuard);
        }
        if candidate.guardian() == admin {
            return Err(VaultError::GuardianIsAdmin);
        }
        // Fails if the guard has no policy for the vault's asset.
        candidate.headroom(&Vault::query_asset(&env));
        env.storage().instance().set(&StorageKey::Guard, &guard);
        bump_instance(&env);
        Ok(())
    }

    pub fn guard(env: Env) -> Result<Address, VaultError> {
        env.storage()
            .instance()
            .get(&StorageKey::Guard)
            .ok_or(VaultError::Unbound)
    }

    /// Owner of a queued or cancelled entry that has not been restored.
    pub fn claim_owner(env: Env, id: u64) -> Option<Address> {
        env.storage().persistent().get(&StorageKey::Claim(id))
    }

    /// Guardian: cancel a queued entry and give the owner the shares back, at once.
    pub fn veto(env: Env, id: u64) -> Result<i128, VaultError> {
        let guard = OutflowGuardClient::new(&env, &Self::guard(env.clone())?);
        guard.guardian().require_auth();
        guard.cancel(&id);
        Self::restore(env, id)
    }

    /// Anyone: give the owner shares for an entry the guardian cancelled on the
    /// guard directly. Returns the number of shares.
    pub fn restore(env: Env, id: u64) -> Result<i128, VaultError> {
        let guard = OutflowGuardClient::new(&env, &Self::guard(env.clone())?);
        let key = StorageKey::Claim(id);
        let owner: Address = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(VaultError::NothingToReclaim)?;
        let amount = guard
            .returnable(&id)
            .ok_or(VaultError::NothingToReclaim)?
            .amount;
        // Price the shares before the assets return, exactly as a deposit would.
        let shares = Vault::preview_deposit(&env, amount);
        guard.reclaim(&id);
        total_supply::mint(&env, &owner, shares);
        env.storage().persistent().remove(&key);
        bump_instance(&env);
        Restored {
            id,
            owner,
            assets: amount,
            shares,
        }
        .publish(&env);
        Ok(shares)
    }

    /// Extend the vault's storage lifetime and the listed claims. Anyone may call.
    pub fn keep_alive(env: Env, ids: Vec<u64>) {
        bump_instance(&env);
        for id in ids.iter() {
            let key = StorageKey::Claim(id);
            if env.storage().persistent().has(&key) {
                bump_claim(&env, &key);
            }
        }
    }
}

#[contractimpl(contracttrait)]
impl FungibleToken for GuardedVault {
    type ContractType = Compose<(Vault,)>;

    fn decimals(e: &Env) -> u32 {
        Vault::decimals(e)
    }

    fn transfer(e: &Env, from: Address, to: MuxedAddress, amount: i128) {
        bump_instance(e);
        Base::transfer(e, &from, &to, amount);
    }
}

#[contractimpl(contracttrait)]
impl FungibleTotalSupply for GuardedVault {}

#[contractimpl(contracttrait)]
impl FungibleVault for GuardedVault {
    fn deposit(e: &Env, assets: i128, receiver: Address, from: Address, operator: Address) -> i128 {
        bump_instance(e);
        Vault::deposit(e, assets, receiver, from, operator)
    }

    fn mint(e: &Env, shares: i128, receiver: Address, from: Address, operator: Address) -> i128 {
        bump_instance(e);
        Vault::mint(e, shares, receiver, from, operator)
    }

    fn withdraw(
        e: &Env,
        assets: i128,
        receiver: Address,
        owner: Address,
        operator: Address,
    ) -> i128 {
        operator.require_auth();
        if assets > Vault::max_withdraw(e, owner.clone()) {
            panic_with_error!(e, VaultTokenError::VaultExceededMaxWithdraw);
        }
        let shares = Vault::preview_withdraw(e, assets);
        pay_through_guard(e, &receiver, &owner, assets, shares, &operator);
        shares
    }

    fn redeem(e: &Env, shares: i128, receiver: Address, owner: Address, operator: Address) -> i128 {
        operator.require_auth();
        if shares > Vault::max_redeem(e, owner.clone()) {
            panic_with_error!(e, VaultTokenError::VaultExceededMaxRedeem);
        }
        let assets = Vault::preview_redeem(e, shares);
        if assets == 0 && shares > 0 {
            panic_with_error!(e, VaultTokenError::VaultZeroAssets);
        }
        pay_through_guard(e, &receiver, &owner, assets, shares, &operator);
        assets
    }
}

/// The only line of asset-moving code that differs from a plain SEP-56 vault:
/// OpenZeppelin burns the shares and sends the assets to the guard, not to the
/// receiver, and the guard decides how much reaches the receiver now.
fn pay_through_guard(
    e: &Env,
    receiver: &Address,
    owner: &Address,
    assets: i128,
    shares: i128,
    operator: &Address,
) {
    let guard: Address = e
        .storage()
        .instance()
        .get(&StorageKey::Guard)
        .unwrap_or_else(|| panic_with_error!(e, VaultError::Unbound));
    Vault::withdraw_internal(e, &guard, owner, assets, shares, operator);
    let result =
        OutflowGuardClient::new(e, &guard).request(&Vault::query_asset(e), receiver, &assets);
    if let Some(id) = result.queued {
        let key = StorageKey::Claim(id);
        e.storage().persistent().set(&key, owner);
        bump_claim(e, &key);
    }
    bump_instance(e);
    emit_withdraw(e, operator, receiver, owner, assets, shares);
}

fn bump_instance(e: &Env) {
    let max = e.storage().max_ttl();
    e.storage()
        .instance()
        .extend_ttl(TTL_THRESHOLD.min(max), TTL_EXTEND_TO.min(max));
}

fn bump_claim(e: &Env, key: &StorageKey) {
    let max = e.storage().max_ttl();
    e.storage()
        .persistent()
        .extend_ttl(key, TTL_THRESHOLD.min(max), TTL_EXTEND_TO.min(max));
}
