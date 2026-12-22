use soroban_sdk::{Env, Vec, contracttype};

const BUCKETS_PER_WINDOW: u64 = 12;
const MAX_BUCKETS: u32 = 13;
const MAX_WINDOW_SECS: u64 = 86_400;

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
struct Bucket {
    index: u64,
    paid: i128,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Window {
    buckets: Vec<Bucket>,
    last_paid_at: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WindowError {
    BadConfig,
    BadAmount,
    NoHeadroom,
    ClockRegressed,
    Invariant,
    Math,
}

struct Scan {
    index: u64,
    headroom: i128,
    current: Option<(u32, Bucket)>,
    inactive: Option<u32>,
}

impl Window {
    pub(crate) fn new(env: &Env) -> Window {
        // Every slot exists from the start, so the record's size never changes. A
        // payment that grew it between simulation and execution would exceed the
        // simulated write budget and fail.
        let mut buckets = Vec::new(env);
        for _ in 0..MAX_BUCKETS {
            buckets.push_back(Bucket { index: 0, paid: 0 });
        }
        Self {
            buckets,
            last_paid_at: None,
        }
    }

    pub(crate) fn headroom(
        &self,
        now: u64,
        window_secs: u64,
        cap: i128,
    ) -> Result<i128, WindowError> {
        Ok(self.scan(now, window_secs, cap)?.headroom)
    }

    pub(crate) fn charge(
        &mut self,
        now: u64,
        window_secs: u64,
        cap: i128,
        amount: i128,
    ) -> Result<(), WindowError> {
        if amount <= 0 {
            return Err(WindowError::BadAmount);
        }
        let scan = self.scan(now, window_secs, cap)?;
        if amount > scan.headroom {
            return Err(WindowError::NoHeadroom);
        }

        // Accumulate into the current tag or place a fresh tag in a verified inactive slot.
        // Do not change either field until all validation and checked arithmetic have passed.
        if let Some((slot, mut bucket)) = scan.current {
            bucket.paid = bucket.paid.checked_add(amount).ok_or(WindowError::Math)?;
            self.buckets.set(slot, bucket);
        } else {
            let bucket = Bucket {
                index: scan.index,
                paid: amount,
            };
            if let Some(slot) = scan.inactive {
                self.buckets.set(slot, bucket);
            } else if self.buckets.len() < MAX_BUCKETS {
                self.buckets.push_back(bucket);
            } else {
                return Err(WindowError::Invariant);
            }
        }
        self.last_paid_at = Some(now);
        Ok(())
    }

    fn scan(&self, now: u64, window_secs: u64, cap: i128) -> Result<Scan, WindowError> {
        if cap <= 0
            || !(BUCKETS_PER_WINDOW..=MAX_WINDOW_SECS).contains(&window_secs)
            || !window_secs.is_multiple_of(BUCKETS_PER_WINDOW)
        {
            return Err(WindowError::BadConfig);
        }
        if self.last_paid_at.is_some_and(|last| now < last) {
            return Err(WindowError::ClockRegressed);
        }
        if self.buckets.len() > MAX_BUCKETS {
            return Err(WindowError::Invariant);
        }

        let width = window_secs / BUCKETS_PER_WINDOW;
        let index = now / width;
        let oldest = now.saturating_sub(window_secs - 1) / width;
        let last_index = self.last_paid_at.map(|last| last / width);
        let mut scan = Scan {
            index,
            headroom: cap,
            current: None,
            inactive: None,
        };
        let mut active_tags = 0_u16;
        let mut paid = 0_i128;
        let mut found_last = false;
        for slot in 0..self.buckets.len() {
            let bucket = self
                .buckets
                .try_get_unchecked(slot)
                .map_err(|_| WindowError::Invariant)?;
            // An unused slot: charges are always positive.
            if bucket.paid == 0 {
                scan.inactive.get_or_insert(slot);
                continue;
            }
            if bucket.paid < 0
                || bucket.paid > cap
                || last_index.is_none_or(|last| bucket.index > last)
            {
                return Err(WindowError::Invariant);
            }

            found_last |= Some(bucket.index) == last_index;
            if bucket.index < oldest {
                if scan.inactive.is_none() {
                    scan.inactive = Some(slot);
                }
                continue;
            }

            // Active tags are relative to the oldest live bucket. Their offsets are 0..=12:
            // the inclusive seconds can overlap at most thirteen buckets.
            let bit = 1_u16 << (bucket.index - oldest);
            if active_tags & bit != 0 {
                return Err(WindowError::Invariant);
            }
            active_tags |= bit;
            paid = paid.checked_add(bucket.paid).ok_or(WindowError::Math)?;
            if paid > cap {
                return Err(WindowError::Invariant);
            }
            if bucket.index == index {
                scan.current = Some((slot, bucket));
            }
        }
        if last_index.is_some() && !found_last {
            return Err(WindowError::Invariant);
        }

        scan.headroom = cap.checked_sub(paid).ok_or(WindowError::Math)?;
        Ok(scan)
    }
}

#[cfg(test)]
mod tests {
    use super::{Bucket, Window, WindowError};
    use soroban_sdk::Env;

    #[test]
    fn window_holds_the_oldest_bucket_until_it_is_entirely_expired() {
        let env = Env::default();
        let mut window = Window::new(&env);
        assert_eq!(window.charge(1000, 120, 10, 10), Ok(()));
        for now in [1000, 1119, 1120, 1128] {
            assert_eq!(window.headroom(now, 120, 10), Ok(0));
        }
        assert_eq!(window.headroom(1129, 120, 10), Ok(10));
        assert_eq!(window.charge(1129, 120, 10, 10), Ok(()));

        let mut last_second = Window::new(&env);
        assert_eq!(last_second.charge(1009, 120, 10, 10), Ok(()));
        assert_eq!(last_second.headroom(1128, 120, 10), Ok(0));
        assert_eq!(last_second.headroom(1129, 120, 10), Ok(10));
    }

    #[test]
    fn window_accumulates_repeated_timestamps_and_rejects_bad_debits() {
        let env = Env::default();
        let mut window = Window::new(&env);
        assert_eq!(window.charge(1000, 120, 10, 4), Ok(()));
        assert_eq!(window.charge(1000, 120, 10, 5), Ok(()));
        assert_eq!(window.buckets.iter().filter(|b| b.paid > 0).count(), 1);
        assert_eq!(window.headroom(1000, 120, 10), Ok(1));
        let before = window.clone();
        for amount in [0, -1, i128::MIN] {
            assert_eq!(
                window.charge(1001, 120, 10, amount),
                Err(WindowError::BadAmount)
            );
        }
        assert_eq!(
            window.charge(1001, 120, 10, 2),
            Err(WindowError::NoHeadroom)
        );
        assert_eq!(window.buckets, before.buckets);
        assert_eq!(window.last_paid_at, before.last_paid_at);
        assert_eq!(window.charge(1000, 120, 10, 1), Ok(()));
        assert_eq!(window.headroom(1000, 120, 10), Ok(0));
    }

    #[test]
    fn window_matches_bucket_reference_without_exceeding_exact_budget() {
        use std::vec::Vec;

        let env = Env::default();
        let mut window = Window::new(&env);
        let mut paid = Vec::<(u64, i128)>::new();
        let mut rejected = 0;
        let mut saw_conservative_holdback = false;
        const W: u64 = 120;
        const CAP: i128 = 77;

        // Sixteen distinct buckets span fifteen boundaries; some attempts share a timestamp.
        for bucket in 0..16 {
            for (offset, amount) in [(0, 1), (0, 3), (4, 2), (9, 80)] {
                let now: u64 = bucket * 10 + offset;
                let oldest = (now + 1).saturating_sub(W);
                let exact: i128 = paid
                    .iter()
                    .filter(|&&(at, _)| (oldest..=now).contains(&at))
                    .map(|&(_, amount)| amount)
                    .sum();
                let conservative: i128 = paid
                    .iter()
                    .filter(|&&(at, _)| at + (9 - at % 10) >= oldest)
                    .map(|&(_, amount)| amount)
                    .sum();
                saw_conservative_holdback |= conservative > exact;
                assert!(conservative >= exact);
                assert_eq!(window.headroom(now, W, CAP), Ok(CAP - conservative));
                let result = window.charge(now, W, CAP, amount);
                if amount <= CAP - conservative {
                    assert_eq!(result, Ok(()));
                    assert!(exact + amount <= CAP);
                    paid.push((now, amount));
                } else {
                    assert_eq!(result, Err(WindowError::NoHeadroom));
                    rejected += 1;
                    assert_eq!(window.headroom(now, W, CAP), Ok(CAP - conservative));
                }
                assert!(window.buckets.len() <= 13);
            }
        }

        assert!(paid.len() > 15);
        assert!(rejected > 15);
        assert!(saw_conservative_holdback);
        assert_eq!(window.buckets.len(), 13);
        assert_eq!(window.headroom(10_000, W, CAP), Ok(CAP));
        assert_eq!(window.charge(10_000, W, CAP, CAP), Ok(()));
        assert_eq!(window.headroom(10_000, W, CAP), Ok(0));
        assert_eq!(window.buckets.len(), 13);
    }

    #[test]
    fn window_record_keeps_one_size_as_buckets_fill() {
        let env = Env::default();
        let mut window = Window::new(&env);
        for bucket in 0..40 {
            assert_eq!(window.charge(1000 + bucket * 10, 120, 100, 1), Ok(()));
            assert_eq!(window.buckets.len(), 13);
        }
    }

    #[test]
    fn window_validates_policy_time_and_maximum_cap() {
        let env = Env::default();
        let mut window = Window::new(&env);
        for (seconds, cap) in [
            (0, 10),
            (11, 10),
            (13, 10),
            (86_412, 10),
            (120, 0),
            (120, -1),
        ] {
            assert_eq!(
                window.headroom(42, seconds, cap),
                Err(WindowError::BadConfig)
            );
            assert_eq!(
                window.charge(42, seconds, cap, 1),
                Err(WindowError::BadConfig)
            );
        }
        for seconds in [12, 86_400] {
            assert_eq!(window.headroom(0, seconds, 1), Ok(1));
        }
        assert_eq!(window.headroom(0, 120, i128::MAX), Ok(i128::MAX));
        assert_eq!(window.charge(0, 120, i128::MAX, i128::MAX - 1), Ok(()));
        assert_eq!(window.charge(0, 120, i128::MAX, 1), Ok(()));
        assert_eq!(window.headroom(0, 120, i128::MAX), Ok(0));
        assert_eq!(
            window.charge(1, 120, i128::MAX, 1),
            Err(WindowError::NoHeadroom)
        );
        assert_eq!(window.charge(u64::MAX, 120, i128::MAX, i128::MAX), Ok(()));
        assert_eq!(window.headroom(u64::MAX, 120, i128::MAX), Ok(0));
        let before = window.clone();
        assert_eq!(
            window.headroom(u64::MAX - 1, 120, i128::MAX),
            Err(WindowError::ClockRegressed)
        );
        assert_eq!(
            window.charge(u64::MAX - 1, 120, i128::MAX, 1),
            Err(WindowError::ClockRegressed)
        );
        assert_eq!(window.buckets, before.buckets);
        assert_eq!(window.last_paid_at, before.last_paid_at);
    }

    #[test]
    fn window_rejects_corrupt_bucket_state_without_mutation() {
        let env = Env::default();
        let check = |entries: &[(u64, i128)], last_paid_at, cap, error| {
            let mut window = Window::new(&env);
            window.buckets = soroban_sdk::Vec::new(&env);
            for &(index, paid) in entries {
                window.buckets.push_back(Bucket { index, paid });
            }
            window.last_paid_at = last_paid_at;
            let before = window.clone();
            assert_eq!(window.headroom(1120, 120, cap), Err(error));
            assert_eq!(window.charge(1120, 120, cap, 1), Err(error));
            assert_eq!(window.buckets, before.buckets);
            assert_eq!(window.last_paid_at, before.last_paid_at);
        };

        let invalid = WindowError::Invariant;
        check(&[(100, 1), (100, 1)], Some(1000), 10, invalid);
        check(&[(100, 1), (113, 1)], Some(1000), 10, invalid);
        check(&[(100, 1), (101, 1)], Some(1000), 10, invalid);
        check(&[(99, -1), (100, 1)], Some(1000), 10, invalid);
        check(&[(100, 6), (101, 5)], Some(1010), 10, invalid);
        check(&[(100, 1)], None, 10, invalid);
        check(&[], Some(1000), 10, invalid);
        check(&[(100, 1)], Some(1010), 10, invalid);
        check(&[(100, 1); 14], Some(1000), 100, invalid);
        check(
            &[(100, i128::MAX), (101, 1)],
            Some(1010),
            i128::MAX,
            WindowError::Math,
        );
    }
}
