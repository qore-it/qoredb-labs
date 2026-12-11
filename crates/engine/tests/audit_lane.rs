use std::time::{Duration, Instant};

use qoredb::{
    AuditBudget, AuditLane, CommitRequest, Cut, Error, Mutation, Operation, PageLimits, Store,
    StoreOptions,
};
use tempfile::tempdir;

const TIMEOUT: Duration = Duration::from_secs(10);
const FAST: Duration = Duration::from_nanos(1);

fn request(id: &str, entity: &str, payload: &str) -> CommitRequest {
    CommitRequest {
        request_id: id.to_owned(),
        mutations: vec![Mutation {
            entity: entity.to_owned(),
            event_time: None,
            operation: Operation::Put {
                payload: payload.to_owned(),
            },
        }],
    }
}

fn populated(events: usize) -> (tempfile::TempDir, Store) {
    let temp = tempdir().unwrap();
    let mut store = Store::create(temp.path().join("db"), StoreOptions::default()).unwrap();
    for index in 0..events {
        store
            .commit(&request(
                &format!("request-{index}"),
                &format!("entity-{index}"),
                "payload",
            ))
            .unwrap();
    }
    (temp, store)
}

fn budget(interval: Duration, rows: usize) -> AuditBudget {
    AuditBudget {
        limits: PageLimits {
            rows,
            ..PageLimits::default()
        },
        interval,
    }
}

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while Instant::now() < deadline {
        if condition() {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn pages_a_real_store_to_the_published_cut() {
    let (_temp, store) = populated(5);
    let info = store.info().unwrap();
    let cut = store.pin(None).unwrap();
    let reader = store.audit_reader().unwrap();
    let lane = AuditLane::start(reader, budget(FAST, 1)).unwrap();

    lane.publish(cut).unwrap();
    wait_until("full audit", || {
        lane.progress().audited_through == cut.sequence
    });
    let before = lane.progress();
    assert_eq!(before.target, Some(cut));
    assert_eq!(before.pages, cut.sequence);
    assert_eq!(before.events, info.events);
    assert!(before.decoded_bytes > 0);
    assert_eq!(before.peak_lag, cut.sequence);
    assert!(!before.in_flight);
    assert!(before.failure.is_none());

    let after = lane.stop().unwrap();
    assert_eq!(after.target, Some(cut));
    assert_eq!(after.audited_through, cut.sequence);
    assert_eq!(after.pages, before.pages);
    assert_eq!(after.events, before.events);
    assert!(after.failure.is_none());
}

#[test]
fn publish_refuses_foreign_and_backward_real_cuts() {
    let (_temp, store) = populated(3);
    let cut = store.pin(None).unwrap();
    let other = Store::create(_temp.path().join("other"), StoreOptions::default()).unwrap();
    let foreign = other.pin(None).unwrap();
    assert_ne!(foreign.store_id, cut.store_id);

    let reader = store.audit_reader().unwrap();
    let lane = AuditLane::start(reader, budget(FAST, 2)).unwrap();
    assert!(matches!(
        lane.publish(foreign),
        Err(Error::Invalid("audit cut belongs to another store"))
    ));
    lane.publish(cut).unwrap();
    assert!(matches!(
        lane.publish(Cut {
            store_id: cut.store_id,
            sequence: cut.sequence - 1,
        }),
        Err(Error::Invalid("audit cut moved backward"))
    ));
    let after = lane.stop().unwrap();
    assert_eq!(after.target, Some(cut));
    assert!(after.failure.is_none());
}

#[test]
fn real_worker_failure_is_observable_and_halts() {
    let (_temp, store) = populated(2);
    let cut = store.pin(None).unwrap();
    let reader = store.audit_reader().unwrap();
    drop(store);

    let lane = AuditLane::start(reader, budget(FAST, 1)).unwrap();
    lane.publish(cut).unwrap();
    wait_until("worker failure", || lane.progress().failure.is_some());
    let progress = lane.progress();
    assert_eq!(progress.pages, 0);
    assert_eq!(progress.audited_through, 0);
    assert!(!progress.in_flight);
    assert!(
        progress
            .failure
            .as_deref()
            .is_some_and(|failure| failure.contains("audit source is closed")),
        "unexpected failure: {:?}",
        progress.failure
    );
    assert!(matches!(
        lane.publish(Cut {
            store_id: cut.store_id,
            sequence: cut.sequence,
        }),
        Err(Error::Invalid("audit lane worker has failed"))
    ));

    let after = lane.stop().unwrap();
    assert!(after.failure.is_some());
}

#[test]
fn stop_cancels_a_real_lane_between_pages() {
    let (_temp, store) = populated(5);
    let cut = store.pin(None).unwrap();
    let reader = store.audit_reader().unwrap();
    let lane = AuditLane::start(reader, budget(Duration::from_secs(3600), 1)).unwrap();
    lane.publish(cut).unwrap();
    wait_until("first audit page", || lane.progress().pages >= 1);

    let after = lane.stop().unwrap();
    assert_eq!(after.target, Some(cut));
    assert_eq!(after.audited_through, 1);
    assert_eq!(after.pages, 1);
    assert!(after.audited_through < cut.sequence);
    assert!(after.failure.is_none());
}
