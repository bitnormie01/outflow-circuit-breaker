use soroban_sdk::{
    testutils::{
        Ledger,
        storage::{Instance as _, Persistent as _},
    },
    token::TokenClient,
    vec,
};

use crate::{
    OutflowGuardClient,
    state::{StorageKey, TTL_EXTEND_TO, TTL_THRESHOLD},
    test_support::{ControllerClient, Fixture, fixture},
};

const DAY: u32 = 17_280;

/// Live ledgers left for the instance, the asset record and queue entry 1.
fn ttls(f: &Fixture) -> [u32; 3] {
    f.env.as_contract(&f.guard, || {
        let storage = f.env.storage();
        [
            storage.instance().get_ttl(),
            storage
                .persistent()
                .get_ttl(&StorageKey::Asset(f.token.clone())),
            storage.persistent().get_ttl(&StorageKey::Queue(1)),
        ]
    })
}

fn pass_days(f: &Fixture, days: u32) {
    f.env.ledger().with_mut(|ledger| {
        ledger.sequence_number += days * DAY;
        ledger.timestamp += u64::from(days) * 86_400;
    });
}

fn queued_fixture() -> Fixture {
    let f = fixture();
    ControllerClient::new(&f.env, &f.controller).request(&f.guard, &f.token, &f.recipient, &15);
    f
}

#[test]
fn a_request_extends_every_record_far_past_the_longest_review_delay() {
    let f = queued_fixture();
    assert_eq!(ttls(&f), [TTL_EXTEND_TO; 3]);
    const { assert!(TTL_EXTEND_TO > 7 * DAY * 4) };
}

#[test]
fn anyone_can_keep_a_queued_entry_alive_and_it_still_settles() {
    let f = queued_fixture();
    let guard = OutflowGuardClient::new(&f.env, &f.guard);
    // Within the threshold nothing is charged; below it everything is restored.
    pass_days(&f, 10);
    guard.keep_alive(&vec![&f.env, 1]);
    assert_eq!(ttls(&f), [TTL_EXTEND_TO - 10 * DAY; 3]);
    pass_days(&f, 40);
    assert!(ttls(&f)[2] < TTL_THRESHOLD);
    guard.keep_alive(&vec![&f.env, 1, 99]);
    assert_eq!(ttls(&f), [TTL_EXTEND_TO; 3]);

    pass_days(&f, 100);
    assert_eq!(guard.settle(&1), 5);
    assert_eq!(TokenClient::new(&f.env, &f.token).balance(&f.recipient), 15);
}

#[test]
fn a_cancelled_amount_stays_reserved_for_the_controller_until_reclaimed() {
    let f = queued_fixture();
    let guard = OutflowGuardClient::new(&f.env, &f.guard);
    let token = TokenClient::new(&f.env, &f.token);
    f.env.mock_all_auths();
    guard.cancel(&1);
    f.env.set_auths(&[]);
    assert_eq!(guard.returnable(&1).unwrap().amount, 5);
    assert!(guard.try_reclaim(&1).is_err(), "only the controller");
    assert_eq!(token.balance(&f.guard), 90);

    // A later request cannot spend the cancelled amount.
    assert!(
        ControllerClient::new(&f.env, &f.controller)
            .try_request(&f.guard, &f.token, &f.recipient, &86)
            .is_err()
    );
    f.env.mock_all_auths();
    assert_eq!(guard.reclaim(&1), 5);
    assert_eq!(token.balance(&f.controller), 5);
    assert_eq!(token.balance(&f.guard), 85);
    assert!(guard.try_reclaim(&1).is_err());
}

#[test]
fn views_report_capacity_and_the_next_id() {
    let f = fixture();
    let guard = OutflowGuardClient::new(&f.env, &f.guard);
    assert_eq!((guard.headroom(&f.token), guard.next_id()), (10, 1));
    ControllerClient::new(&f.env, &f.controller).request(&f.guard, &f.token, &f.recipient, &15);
    assert_eq!((guard.headroom(&f.token), guard.next_id()), (0, 2));
    assert_eq!(guard.policies().len(), 2);
}
