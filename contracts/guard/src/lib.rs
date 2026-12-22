#![cfg_attr(not(test), no_std)]

use soroban_sdk::{Address, Env, MuxedAddress, Vec, contract, contractimpl, token::TokenClient};

mod events;
mod state;
mod types;
mod window;

pub use types::{AssetPolicy, GuardError, Pending, Returnable, Withdrawal};

#[contract]
pub struct OutflowGuard;

#[contractimpl]
impl OutflowGuard {
    /// The trusted deployer supplies the controller contract address, a separate guardian
    /// account, and known Stellar Asset Contract addresses. Configuration validation is not
    /// verification of a role's ownership or of the token's deployed code.
    pub fn __constructor(
        env: Env,
        controller: Address,
        guardian: Address,
        policies: Vec<AssetPolicy>,
    ) {
        state::initialize(&env, controller, guardian, policies);
    }

    pub fn controller(env: Env) -> Address {
        state::config(&env).controller
    }

    pub fn guardian(env: Env) -> Address {
        state::config(&env).guardian
    }

    pub fn request(
        env: Env,
        token: Address,
        recipient: Address,
        amount: i128,
    ) -> Result<Withdrawal, GuardError> {
        state::config(&env).controller.require_auth();
        if amount <= 0 {
            return Err(GuardError::BadAmount);
        }
        let guard = env.current_contract_address();
        if recipient == guard {
            return Err(GuardError::BadRecipient);
        }

        let (policy, mut asset) = state::load_asset(&env, &token)?;
        let client = TokenClient::new(&env, &token);
        let balance = client.balance(&guard);
        if balance < 0 {
            return Err(GuardError::Invariant);
        }
        let free = balance
            .checked_sub(asset.reserved)
            .and_then(|free| free.checked_sub(asset.returnable))
            .ok_or(GuardError::Math)?;
        if amount > free {
            return Err(GuardError::InsufficientFreeBalance);
        }

        let now = env.ledger().timestamp();
        let headroom = asset
            .window
            .headroom(now, policy.window_secs, policy.cap)
            .map_err(map_window_error)?;
        let paid = amount.min(headroom);
        let remaining = amount.checked_sub(paid).ok_or(GuardError::Math)?;

        let queue = if remaining > 0 {
            if asset.pending_count == state::MAX_PENDING {
                return Err(GuardError::QueueFull);
            }
            let (id, next_id) = state::next_pending_id(&env)?;
            let ready_at = now
                .checked_add(policy.review_secs)
                .ok_or(GuardError::Math)?;
            asset.reserved = asset
                .reserved
                .checked_add(remaining)
                .ok_or(GuardError::Math)?;
            asset.pending_count = asset.pending_count.checked_add(1).ok_or(GuardError::Math)?;
            Some((
                Pending {
                    id,
                    token: token.clone(),
                    recipient: recipient.clone(),
                    remaining,
                    ready_at,
                },
                next_id,
            ))
        } else {
            None
        };

        if paid > 0 {
            asset
                .window
                .charge(now, policy.window_secs, policy.cap, paid)
                .map_err(map_window_error)?;
        }
        state::save_asset(&env, &token, &asset);
        if let Some((record, next_id)) = &queue {
            state::save_pending(&env, record);
            state::save_next_id(&env, *next_id);
        }

        // The guard authorizes only its own direct SAC transfer. A SAC error aborts the
        // invocation and reverts the rolling charge, reservation, and ID allocation.
        if paid > 0 {
            client.transfer(&guard, MuxedAddress::from(&recipient), &paid);
            events::Paid {
                token,
                recipient,
                amount: paid,
            }
            .publish(&env);
        }
        let queued = queue.map(|(record, _)| {
            events::Queued {
                id: record.id,
                token: record.token,
                recipient: record.recipient,
                remaining: record.remaining,
                ready_at: record.ready_at,
            }
            .publish(&env);
            record.id
        });
        Ok(Withdrawal { paid, queued })
    }

    pub fn pending(env: Env, id: u64) -> Option<Pending> {
        state::pending(&env, id)
    }

    pub fn policies(env: Env) -> Vec<AssetPolicy> {
        state::config(&env).policies
    }

    /// The ID the next queued entry will get. Every open entry has a smaller ID.
    pub fn next_id(env: Env) -> Result<u64, GuardError> {
        env.storage()
            .instance()
            .get(&state::StorageKey::NextId)
            .ok_or(GuardError::Invariant)
    }

    /// How much of `token` could be paid out right now.
    pub fn headroom(env: Env, token: Address) -> Result<i128, GuardError> {
        let (policy, asset) = state::load_asset(&env, &token)?;
        asset
            .window
            .headroom(env.ledger().timestamp(), policy.window_secs, policy.cap)
            .map_err(map_window_error)
    }

    /// A cancelled amount the controller has not taken back yet.
    pub fn returnable(env: Env, id: u64) -> Option<Returnable> {
        env.storage()
            .persistent()
            .get(&state::StorageKey::Returnable(id))
    }

    /// Extend the storage lifetime of the contract, its asset records and the
    /// listed queue entries. Anyone may call this and pay the rent.
    pub fn keep_alive(env: Env, ids: Vec<u64>) {
        state::bump_instance(&env);
        for policy in state::config(&env).policies.iter() {
            state::bump(&env, &state::StorageKey::Asset(policy.token));
        }
        let storage = env.storage().persistent();
        for id in ids.iter() {
            for key in [
                state::StorageKey::Queue(id),
                state::StorageKey::Returnable(id),
            ] {
                if storage.has(&key) {
                    state::bump(&env, &key);
                }
            }
        }
    }

    /// Send a cancelled amount back to the controller it came from.
    pub fn reclaim(env: Env, id: u64) -> Result<i128, GuardError> {
        let controller = state::config(&env).controller;
        controller.require_auth();
        let key = state::StorageKey::Returnable(id);
        let record: Returnable = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(GuardError::QueueNotFound)?;
        let (_, mut asset) = state::load_asset(&env, &record.token)?;
        asset.returnable = asset
            .returnable
            .checked_sub(record.amount)
            .ok_or(GuardError::Invariant)?;
        state::save_asset(&env, &record.token, &asset);
        env.storage().persistent().remove(&key);
        TokenClient::new(&env, &record.token).transfer(
            &env.current_contract_address(),
            MuxedAddress::from(&controller),
            &record.amount,
        );
        events::Reclaimed {
            id,
            token: record.token,
            amount: record.amount,
        }
        .publish(&env);
        Ok(record.amount)
    }

    /// Cancel an open entry. No funds move and no rolling capacity is restored; the
    /// amount stays in the guard until the controller takes it back with `reclaim`.
    pub fn cancel(env: Env, id: u64) -> Result<i128, GuardError> {
        state::config(&env).guardian.require_auth();
        let pending = state::pending(&env, id).ok_or(GuardError::QueueNotFound)?;
        if id == 0 || pending.id != id || pending.remaining <= 0 {
            return Err(GuardError::Invariant);
        }

        let (_, mut asset) = state::load_asset(&env, &pending.token)?;
        asset.reserved = asset
            .reserved
            .checked_sub(pending.remaining)
            .ok_or(GuardError::Invariant)?;
        asset.pending_count = asset
            .pending_count
            .checked_sub(1)
            .ok_or(GuardError::Invariant)?;
        // Successful subtraction alone does not establish a valid reservation total.
        if asset.reserved < i128::from(asset.pending_count)
            || (asset.pending_count == 0 && asset.reserved != 0)
        {
            return Err(GuardError::Invariant);
        }

        asset.returnable = asset
            .returnable
            .checked_add(pending.remaining)
            .ok_or(GuardError::Math)?;
        state::save_asset(&env, &pending.token, &asset);
        env.storage()
            .persistent()
            .remove(&state::StorageKey::Queue(id));
        let key = state::StorageKey::Returnable(id);
        env.storage().persistent().set(
            &key,
            &Returnable {
                token: pending.token.clone(),
                amount: pending.remaining,
            },
        );
        state::bump(&env, &key);
        events::Cancelled {
            id,
            token: pending.token,
            released: pending.remaining,
        }
        .publish(&env);
        Ok(pending.remaining)
    }

    /// Pay the frozen recipient from the same rolling allowance used by requests.
    /// Anyone may call this once the queue entry's review delay has elapsed.
    pub fn settle(env: Env, id: u64) -> Result<i128, GuardError> {
        let mut pending = state::pending(&env, id).ok_or(GuardError::QueueNotFound)?;
        if id == 0 || pending.id != id || pending.remaining <= 0 {
            return Err(GuardError::Invariant);
        }
        let now = env.ledger().timestamp();
        if now < pending.ready_at {
            return Err(GuardError::TooEarly);
        }

        let (policy, mut asset) = state::load_asset(&env, &pending.token)?;
        // The reservation must cover this entire entry as well as the other open
        // entries, even when the current window only allows a partial payment.
        let other_count = asset
            .pending_count
            .checked_sub(1)
            .ok_or(GuardError::Invariant)?;
        let other_reserved = asset
            .reserved
            .checked_sub(pending.remaining)
            .ok_or(GuardError::Invariant)?;
        if other_reserved < i128::from(other_count) || (other_count == 0 && other_reserved != 0) {
            return Err(GuardError::Invariant);
        }

        let guard = env.current_contract_address();
        let client = TokenClient::new(&env, &pending.token);
        let owed = asset
            .reserved
            .checked_add(asset.returnable)
            .ok_or(GuardError::Math)?;
        if client.balance(&guard) < owed {
            return Err(GuardError::Invariant);
        }
        let headroom = asset
            .window
            .headroom(now, policy.window_secs, policy.cap)
            .map_err(map_window_error)?;
        let paid = pending.remaining.min(headroom);
        if paid == 0 {
            return Err(GuardError::NoHeadroom);
        }

        asset
            .window
            .charge(now, policy.window_secs, policy.cap, paid)
            .map_err(map_window_error)?;
        asset.reserved = asset.reserved.checked_sub(paid).ok_or(GuardError::Math)?;
        pending.remaining = pending
            .remaining
            .checked_sub(paid)
            .ok_or(GuardError::Math)?;
        if pending.remaining == 0 {
            asset.pending_count = other_count;
            env.storage()
                .persistent()
                .remove(&state::StorageKey::Queue(id));
        } else {
            state::save_pending(&env, &pending);
        }
        state::save_asset(&env, &pending.token, &asset);

        // As with requests, a failed SAC transfer rolls back the state and events.
        client.transfer(&guard, MuxedAddress::from(&pending.recipient), &paid);
        events::Settled {
            id,
            token: pending.token,
            recipient: pending.recipient,
            paid,
            remaining: pending.remaining,
        }
        .publish(&env);
        Ok(paid)
    }
}

fn map_window_error(error: window::WindowError) -> GuardError {
    use window::WindowError;
    match error {
        WindowError::BadConfig => GuardError::BadConfig,
        WindowError::BadAmount => GuardError::BadAmount,
        WindowError::NoHeadroom => GuardError::NoHeadroom,
        WindowError::ClockRegressed => GuardError::ClockRegressed,
        WindowError::Invariant => GuardError::Invariant,
        WindowError::Math => GuardError::Math,
    }
}

#[cfg(test)]
mod cancel_tests;
#[cfg(test)]
mod config_tests;
#[cfg(test)]
mod durability_tests;
#[cfg(test)]
mod request_tests;
#[cfg(test)]
mod settle_tests;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod ttl_tests;

#[cfg(test)]
mod tests {
    #[test]
    fn scaffold_smoke() {
        let _env = soroban_sdk::Env::default();
    }
}
