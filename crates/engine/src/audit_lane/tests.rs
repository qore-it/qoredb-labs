use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::*;

const STORE: StoreId = StoreId([7; 16]);
const FOREIGN: StoreId = StoreId([9; 16]);
const TIMEOUT: Duration = Duration::from_secs(5);
const FAST: Duration = Duration::from_nanos(1);

fn cut(sequence: u64) -> Cut {
    Cut {
        store_id: STORE,
        sequence,
    }
}

fn budget(interval: Duration) -> AuditBudget {
    AuditBudget {
        limits: PageLimits::default(),
        interval,
    }
}

#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    changed: Condvar,
}

impl Gate {
    fn wait(&self) {
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.changed.wait(open).unwrap();
        }
    }

    fn release(&self) {
        *self.open.lock().unwrap() = true;
        self.changed.notify_all();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Finish {
    #[default]
    Normal,
    Empty,
    ShortCount,
    ZeroDecoded,
    FewerEvents,
}

struct FakeState {
    calls: Mutex<Vec<(Cut, u64)>>,
    step: u64,
    fail_at: Option<u64>,
    panic_at: Option<u64>,
    gate: Option<Arc<Gate>>,
    finish: Finish,
}

impl Default for FakeState {
    fn default() -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            step: 1,
            fail_at: None,
            panic_at: None,
            gate: None,
            finish: Finish::Normal,
        }
    }
}

impl FakeState {
    fn calls(&self) -> Vec<(Cut, u64)> {
        self.calls.lock().unwrap().clone()
    }

    fn calls_len(&self) -> usize {
        self.calls.lock().unwrap().len()
    }
}

struct Fake {
    store_id: StoreId,
    state: Arc<FakeState>,
}

impl AuditSource for Fake {
    fn store_id(&self) -> StoreId {
        self.store_id
    }

    fn audit_page(&mut self, cut: Cut, after: u64, _: PageLimits) -> Result<AuditPage> {
        self.state.calls.lock().unwrap().push((cut, after));
        if let Some(gate) = &self.state.gate {
            gate.wait();
        }
        if self.state.fail_at.is_some_and(|at| after >= at) {
            return Err(Error::Corrupt("synthetic audit failure"));
        }
        assert_ne!(self.state.panic_at, Some(after), "synthetic audit panic");
        let remaining = usize::try_from(cut.sequence.saturating_sub(after)).unwrap();
        let page = match self.state.finish {
            Finish::Normal => {
                let end = after.saturating_add(self.state.step).min(cut.sequence);
                let count = usize::try_from(end - after).unwrap();
                AuditPage {
                    cut,
                    after,
                    next: (end < cut.sequence).then_some(end),
                    transactions: count,
                    events: count,
                    logical_payload_bytes: 0,
                    decoded_bytes: count.saturating_mul(8),
                }
            }
            Finish::Empty => AuditPage {
                cut,
                after,
                next: None,
                transactions: 0,
                events: 0,
                logical_payload_bytes: 0,
                decoded_bytes: 0,
            },
            Finish::ShortCount => AuditPage {
                cut,
                after,
                next: None,
                transactions: 1,
                events: 1,
                logical_payload_bytes: 0,
                decoded_bytes: 8,
            },
            Finish::ZeroDecoded => AuditPage {
                cut,
                after,
                next: None,
                transactions: remaining,
                events: remaining,
                logical_payload_bytes: 0,
                decoded_bytes: 0,
            },
            Finish::FewerEvents => AuditPage {
                cut,
                after,
                next: None,
                transactions: remaining,
                events: remaining.saturating_sub(1),
                logical_payload_bytes: 0,
                decoded_bytes: remaining.saturating_mul(8),
            },
        };
        Ok(page)
    }
}

fn fake(state: Arc<FakeState>) -> Fake {
    Fake {
        store_id: STORE,
        state,
    }
}

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while Instant::now() < deadline {
        if condition() {
            return;
        }
        thread::sleep(Duration::from_millis(1));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn start_requires_a_bounded_nonzero_interval() {
    assert!(matches!(
        AuditLane::start_with(fake(Arc::new(FakeState::default())), budget(Duration::ZERO)),
        Err(Error::Invalid("audit interval must be positive"))
    ));
    assert!(matches!(
        AuditLane::start_with(
            fake(Arc::new(FakeState::default())),
            budget(MAX_INTERVAL + Duration::from_nanos(1))
        ),
        Err(Error::Invalid("audit interval exceeds one hour"))
    ));
    assert!(matches!(
        AuditLane::start_with(fake(Arc::new(FakeState::default())), budget(Duration::MAX)),
        Err(Error::Invalid("audit interval exceeds one hour"))
    ));
    let lane =
        AuditLane::start_with(fake(Arc::new(FakeState::default())), budget(MAX_INTERVAL)).unwrap();
    lane.stop().unwrap();
}

#[test]
fn bounded_pages_advance_only_on_verified_pages() {
    let state = Arc::new(FakeState {
        step: 3,
        ..FakeState::default()
    });
    let lane = AuditLane::start_with(fake(Arc::clone(&state)), budget(FAST)).unwrap();
    assert_eq!(lane.progress().audited_through, 0);
    lane.publish(cut(10)).unwrap();
    wait_until("target audit", || lane.progress().audited_through == 10);
    let progress = lane.progress();
    assert_eq!(progress.target, Some(cut(10)));
    assert_eq!(progress.pages, 4);
    assert_eq!(progress.events, 10);
    assert_eq!(progress.decoded_bytes, 80);
    assert_eq!(progress.peak_lag, 10);
    assert!(!progress.in_flight);
    assert!(progress.failure.is_none());
    let final_progress = lane.stop().unwrap();
    assert_eq!(final_progress.audited_through, 10);
    assert!(final_progress.failure.is_none());
}

#[test]
fn publish_refuses_foreign_and_backward_cuts() {
    let lane = AuditLane::start_with(fake(Arc::new(FakeState::default())), budget(FAST)).unwrap();
    let foreign = Cut {
        store_id: FOREIGN,
        sequence: 10,
    };
    assert!(matches!(
        lane.publish(foreign),
        Err(Error::Invalid("audit cut belongs to another store"))
    ));
    lane.publish(cut(10)).unwrap();
    lane.publish(cut(10)).unwrap();
    assert!(matches!(
        lane.publish(cut(9)),
        Err(Error::Invalid("audit cut moved backward"))
    ));
    lane.publish(cut(11)).unwrap();
    let final_progress = lane.stop().unwrap();
    assert_eq!(final_progress.target, Some(cut(11)));
    assert!(final_progress.failure.is_none());
}

#[test]
fn in_flight_pages_coalesce_to_the_latest_target() {
    let gate = Arc::new(Gate::default());
    let state = Arc::new(FakeState {
        step: 5,
        gate: Some(Arc::clone(&gate)),
        ..FakeState::default()
    });
    let lane = AuditLane::start_with(fake(Arc::clone(&state)), budget(FAST)).unwrap();
    lane.publish(cut(10)).unwrap();
    wait_until("first page to start", || {
        state.calls_len() == 1 && lane.progress().in_flight
    });
    lane.publish(cut(100)).unwrap();
    let racing = lane.progress();
    assert_eq!(racing.target, Some(cut(100)));
    assert_eq!(racing.audited_through, 0);
    assert_eq!(racing.peak_lag, 100);
    assert!(matches!(
        lane.publish(cut(50)),
        Err(Error::Invalid("audit cut moved backward"))
    ));
    gate.release();
    wait_until("coalesced audit", || lane.progress().audited_through == 100);
    let progress = lane.progress();
    assert!(progress.pages > 2);
    assert_eq!(progress.events, 100);
    assert!(progress.failure.is_none());
    let calls = state.calls();
    assert_eq!(calls.first(), Some(&(cut(10), 0)));
    assert!(
        calls[1..].iter().all(|(target, _)| target.sequence == 100),
        "no page may run against the superseded target: {calls:?}"
    );
    assert!(calls.iter().all(|(target, _)| target.sequence != 50));
    let final_progress = lane.stop().unwrap();
    assert_eq!(final_progress.target, Some(cut(100)));
    assert_eq!(final_progress.audited_through, 100);
}

#[test]
fn worker_failure_halts_and_refuses_later_publishes() {
    let state = Arc::new(FakeState {
        fail_at: Some(0),
        ..FakeState::default()
    });
    let lane = AuditLane::start_with(fake(state), budget(FAST)).unwrap();
    lane.publish(cut(5)).unwrap();
    wait_until("failure", || lane.progress().failure.is_some());
    let progress = lane.progress();
    assert_eq!(progress.pages, 0);
    assert_eq!(progress.audited_through, 0);
    assert!(!progress.in_flight);
    assert!(
        progress
            .failure
            .as_deref()
            .is_some_and(|failure| failure.contains("synthetic audit failure"))
    );
    assert!(matches!(
        lane.publish(cut(6)),
        Err(Error::Invalid("audit lane worker has failed"))
    ));
    let final_progress = lane.stop().unwrap();
    assert!(final_progress.failure.is_some());
}

#[test]
fn stop_cancels_between_pages_and_reports_the_final_snapshot() {
    let lane = AuditLane::start_with(
        fake(Arc::new(FakeState::default())),
        budget(Duration::from_secs(60)),
    )
    .unwrap();
    lane.publish(cut(100)).unwrap();
    wait_until("first page", || lane.progress().pages >= 1);
    let final_progress = lane.stop().unwrap();
    assert_eq!(final_progress.target, Some(cut(100)));
    assert_eq!(final_progress.audited_through, 1);
    assert_eq!(final_progress.pages, 1);
    assert!(final_progress.failure.is_none());
}

#[test]
fn worker_panic_is_visible_before_join() {
    let state = Arc::new(FakeState {
        panic_at: Some(1),
        ..FakeState::default()
    });
    let lane = AuditLane::start_with(fake(state), budget(FAST)).unwrap();
    lane.publish(cut(5)).unwrap();
    wait_until("worker panic", || lane.progress().failure.is_some());
    let progress = lane.progress();
    assert_eq!(progress.failure.as_deref(), Some(WORKER_PANICKED));
    assert!(!progress.in_flight);
    assert_eq!(progress.audited_through, 1);
    assert_eq!(progress.pages, 1);
    assert!(lane.publish(cut(6)).is_err());
    assert!(matches!(lane.stop(), Err(Error::Storage(message)) if message == WORKER_PANICKED));
}

#[test]
fn drop_cancels_and_joins_the_worker() {
    let lane = AuditLane::start_with(
        fake(Arc::new(FakeState::default())),
        budget(Duration::from_secs(60)),
    )
    .unwrap();
    lane.publish(cut(100)).unwrap();
    wait_until("first page", || lane.progress().pages >= 1);
    let started = Instant::now();
    drop(lane);
    assert!(started.elapsed() < TIMEOUT);
}

#[test]
fn false_terminal_finishes_do_not_advance_progress() {
    for (finish, fragment) in [
        (Finish::Empty, "does not cover exactly"),
        (Finish::ShortCount, "does not cover exactly"),
        (Finish::ZeroDecoded, "decoded no frame bytes"),
        (Finish::FewerEvents, "fewer events than transactions"),
    ] {
        let state = Arc::new(FakeState {
            finish,
            ..FakeState::default()
        });
        let lane = AuditLane::start_with(fake(state), budget(FAST)).unwrap();
        lane.publish(cut(5)).unwrap();
        wait_until("false terminal failure", || {
            lane.progress().failure.is_some()
        });
        let progress = lane.progress();
        assert_eq!(progress.audited_through, 0, "{finish:?}");
        assert_eq!(progress.pages, 0, "{finish:?}");
        assert!(
            progress
                .failure
                .as_deref()
                .is_some_and(|failure| failure.contains(fragment)),
            "{finish:?}: {:?}",
            progress.failure
        );
    }
}

#[test]
fn a_page_that_does_not_advance_is_a_failure_not_progress() {
    let state = Arc::new(FakeState {
        step: 0,
        ..FakeState::default()
    });
    let lane = AuditLane::start_with(fake(state), budget(FAST)).unwrap();
    lane.publish(cut(5)).unwrap();
    wait_until("cursor failure", || lane.progress().failure.is_some());
    let progress = lane.progress();
    assert_eq!(progress.audited_through, 0);
    assert_eq!(progress.pages, 0);
    assert!(
        progress
            .failure
            .as_deref()
            .is_some_and(|failure| failure.contains("cursor did not advance"))
    );
}
