//! Test instrumentation local to one checked restore thread.
use crate::backup::io::COPY_BUFFER_BYTES;
use std::cell::RefCell;
use std::thread;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_nanos(1_953_125);
const MAX_MARKS: usize = 450_000;
thread_local! {
    static ACTIVE: RefCell<Option<Probe>> = const { RefCell::new(None) };
}

struct Probe {
    expected: u64,
    paced: bool,
    start: Option<Instant>,
    writes: Vec<(Instant, u64)>,
    receiver: Vec<Instant>,
}

struct Clear;

impl Drop for Clear {
    fn drop(&mut self) {
        ACTIVE.with(|cell| {
            cell.take();
        });
    }
}

pub(in crate::backup) fn observe<T>(
    expected: u64,
    paced: bool,
    run: impl FnOnce() -> T,
) -> (T, Progress) {
    let capacity = expected.div_ceil(COPY_BUFFER_BYTES as u64);
    assert!(capacity <= MAX_MARKS as u64);
    ACTIVE.with(|cell| {
        assert!(cell.borrow().is_none());
        cell.replace(Some(Probe {
            expected,
            paced,
            start: None,
            writes: Vec::with_capacity(capacity as usize),
            receiver: Vec::with_capacity(4),
        }));
    });
    let _clear = Clear;
    let result = run();
    let probe = ACTIVE.with(|cell| cell.take().unwrap());
    (result, Progress(probe.writes, probe.receiver))
}

fn delay(previous: Option<Instant>, now: Instant) -> Duration {
    previous.map_or(Duration::ZERO, |t| {
        (t + TICK).saturating_duration_since(now)
    })
}

pub(super) fn before_buffer(total: u64) {
    ACTIVE.with(|cell| {
        let mut probe = cell.borrow_mut();
        let Some(p) = probe.as_mut() else { return };
        if p.paced && total < p.expected {
            let wait = delay(p.start, Instant::now());
            if !wait.is_zero() {
                thread::sleep(wait);
            }
            let now = Instant::now();
            assert!(delay(p.start, now).is_zero());
            p.start = Some(now);
        }
    });
}

pub(super) fn completed(total: u64) {
    ACTIVE.with(|cell| {
        if let Some(p) = cell.borrow_mut().as_mut() {
            assert!(p.writes.len() < MAX_MARKS && total <= p.expected);
            p.writes.push((Instant::now(), total));
        }
    });
}

pub(in crate::backup) fn receiver_boundary() {
    ACTIVE.with(|cell| {
        if let Some(p) = cell.borrow_mut().as_mut() {
            assert!(p.receiver.len() < 4);
            p.receiver.push(Instant::now());
        }
    });
}

pub(in crate::backup) struct Progress(Vec<(Instant, u64)>, Vec<Instant>);

impl Progress {
    pub fn receiver(&self) -> Option<[Instant; 4]> {
        self.1.as_slice().try_into().ok()
    }

    pub fn total(&self) -> u64 {
        self.0.last().map_or(0, |r| r.1)
    }

    pub fn through(&self, at: Instant) -> u64 {
        let n = self.0.partition_point(|r| r.0 <= at);
        if n == 0 { 0 } else { self.0[n - 1].1 }
    }

    pub fn gap(&self, from: Instant, through: Instant) -> Duration {
        let mut last = from;
        let mut longest = Duration::ZERO;
        for &(at, _) in &self.0 {
            if at > through {
                break;
            }
            if at >= from {
                longest = longest.max(at - last);
                last = at;
            }
        }
        longest.max(through - last)
    }
}

#[test]
fn no_credit_after_a_stall_and_edges_count() {
    let t = Instant::now();
    assert_eq!(delay(None, t), Duration::ZERO);
    assert_eq!(delay(Some(t), t), TICK);
    assert_eq!(TICK * 512, Duration::from_secs(1));
    let late = t + TICK * 10;
    assert_eq!(delay(Some(t), late), Duration::ZERO);
    assert_eq!(delay(Some(late), late), TICK);
    let writes = Progress(
        vec![(t + TICK * 3, 100), (t + TICK * 5, 130), (late, 140)],
        vec![],
    );
    assert_eq!(writes.through(t + TICK * 2), 0);
    assert_eq!(writes.through(t + TICK * 5), 130);
    assert_eq!(writes.gap(t, t + TICK * 6), TICK * 3);
    assert_eq!(writes.gap(t + TICK * 2, late), TICK * 5);
    assert_eq!(writes.gap(t, t + TICK * 9), TICK * 4);
    assert_eq!(Progress(Vec::new(), vec![]).gap(t, late), TICK * 10);
}

#[test]
fn partial_buffer_and_observer_lifetime() {
    let bytes = vec![11; COPY_BUFFER_BYTES + 13];
    let mut file = tempfile::tempfile().unwrap();
    let (result, trace) = observe(bytes.len() as u64, true, || {
        super::stream(bytes.as_slice(), u64::MAX, Some(&mut file))
    });
    assert_eq!(result.unwrap().0, trace.total());
    assert_eq!(trace.0.len(), 2);
    assert_eq!(trace.0[0].1, COPY_BUFFER_BYTES as u64);
    assert_eq!(trace.total(), COPY_BUFFER_BYTES as u64 + 13);
    let (_, without_sink) = observe(bytes.len() as u64, false, || {
        super::stream(bytes.as_slice(), u64::MAX, None)
    });
    assert_eq!(without_sink.total(), 0);
}
