use soroban_sdk::{Address, Env, Vec, contracttype};

use crate::{AssetPolicy, GuardError, Pending, window::Window};

const MAX_ASSETS: u32 = 8;
pub(crate) const MAX_PENDING: u32 = 32;
const MIN_WINDOW_SECS: u64 = 12;
const MAX_WINDOW_SECS: u64 = 86_400;
const MAX_REVIEW_SECS: u64 = 604_800;

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum StorageKey {
    Asset(Address),
    Queue(u64),
    Config,
    NextId,
    /// A cancelled reservation waiting for the controller to take it back.
    Returnable(u64),
}

/// About five seconds per ledger on Stellar.
const DAY_IN_LEDGERS: u32 = 17_280;
/// Every record the guard touches is kept alive this long. The longest review
/// delay is 7 days, so a queued entry stays live far beyond its `ready_at`.
pub(crate) const TTL_EXTEND_TO: u32 = 120 * DAY_IN_LEDGERS;
pub(crate) const TTL_THRESHOLD: u32 = 90 * DAY_IN_LEDGERS;

/// Extend the contract instance and code.
pub(crate) fn bump_instance(env: &Env) {
    let max = env.storage().max_ttl();
    env.storage()
        .instance()
        .extend_ttl(TTL_THRESHOLD.min(max), TTL_EXTEND_TO.min(max));
}

/// Extend one persistent record that exists.
pub(crate) fn bump(env: &Env, key: &StorageKey) {
    let max = env.storage().max_ttl();
    env.storage()
        .persistent()
        .extend_ttl(key, TTL_THRESHOLD.min(max), TTL_EXTEND_TO.min(max));
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Config {
    pub(crate) controller: Address,
    pub(crate) guardian: Address,
    pub(crate) policies: Vec<AssetPolicy>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AssetState {
    pub(crate) reserved: i128,
    pub(crate) pending_count: u32,
    /// Cancelled amounts still held for the controller.
    pub(crate) returnable: i128,
    pub(crate) window: Window,
}

pub(crate) fn initialize(
    env: &Env,
    controller: Address,
    guardian: Address,
    policies: Vec<AssetPolicy>,
) {
    if controller == guardian || policies.is_empty() || policies.len() > MAX_ASSETS {
        env.panic_with_error(GuardError::BadConfig);
    }
    for (i, policy) in policies.try_iter().enumerate() {
        let policy = policy.unwrap_or_else(|_| env.panic_with_error(GuardError::BadConfig));
        if policy.cap <= 0
            || !(MIN_WINDOW_SECS..=MAX_WINDOW_SECS).contains(&policy.window_secs)
            || policy.window_secs % 12 != 0
            || !(policy.window_secs..=MAX_REVIEW_SECS).contains(&policy.review_secs)
            || policies
                .iter()
                .take(i)
                .any(|prior| prior.token == policy.token)
        {
            env.panic_with_error(GuardError::BadConfig);
        }
    }

    let storage = env.storage();
    for policy in policies.iter() {
        save_asset(
            env,
            &policy.token,
            &AssetState {
                reserved: 0,
                pending_count: 0,
                returnable: 0,
                window: Window::new(env),
            },
        );
    }
    let instance = storage.instance();
    instance.set(
        &StorageKey::Config,
        &Config {
            controller,
            guardian,
            policies,
        },
    );
    instance.set(&StorageKey::NextId, &1_u64);
    bump_instance(env);
}

pub(crate) fn config(env: &Env) -> Config {
    env.storage()
        .instance()
        .get(&StorageKey::Config)
        .unwrap_or_else(|| env.panic_with_error(GuardError::Invariant))
}

pub(crate) fn load_asset(
    env: &Env,
    token: &Address,
) -> Result<(AssetPolicy, AssetState), GuardError> {
    let policy = config(env)
        .policies
        .iter()
        .find(|policy| &policy.token == token)
        .ok_or(GuardError::UnknownToken)?;
    let asset: AssetState = env
        .storage()
        .persistent()
        .get(&StorageKey::Asset(token.clone()))
        .ok_or(GuardError::Invariant)?;
    if asset.pending_count > MAX_PENDING
        || asset.returnable < 0
        || asset.reserved < i128::from(asset.pending_count)
        || (asset.pending_count == 0 && asset.reserved != 0)
    {
        return Err(GuardError::Invariant);
    }
    Ok((policy, asset))
}

pub(crate) fn save_asset(env: &Env, token: &Address, asset: &AssetState) {
    let key = StorageKey::Asset(token.clone());
    env.storage().persistent().set(&key, asset);
    bump(env, &key);
    bump_instance(env);
}

pub(crate) fn next_pending_id(env: &Env) -> Result<(u64, u64), GuardError> {
    let storage = env.storage();
    let id = storage
        .instance()
        .get(&StorageKey::NextId)
        .ok_or(GuardError::Invariant)?;
    let next_id = u64::checked_add(id, 1).ok_or(GuardError::Math)?;
    if id == 0 || storage.persistent().has(&StorageKey::Queue(id)) {
        return Err(GuardError::Invariant);
    }
    Ok((id, next_id))
}

pub(crate) fn save_next_id(env: &Env, next_id: u64) {
    env.storage().instance().set(&StorageKey::NextId, &next_id);
}

pub(crate) fn pending(env: &Env, id: u64) -> Option<Pending> {
    // Allow the host to deal with restoration. A read never creates a record or catches a
    // host storage failure and treats it as a terminal ID.
    env.storage().persistent().get(&StorageKey::Queue(id))
}

pub(crate) fn save_pending(env: &Env, pending: &Pending) {
    let key = StorageKey::Queue(pending.id);
    env.storage().persistent().set(&key, pending);
    bump(env, &key);
}
