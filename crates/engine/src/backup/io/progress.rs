//! Test instrumentation local to one checked restore thread.
mod worker;
use crate::backup::io::COPY_BUFFER_BYTES;
use std::cell::RefCell;
use std::fs::File;
use std::io;
use std::thread;
use std::time::{Duration, Instant};
pub(super) use worker::Syncer;

const TICK: Duration = Duration::from_nanos(1_953_125);
const MAX_MARKS: usize = 450_000;
const PERIODIC_SYNC_BYTES: u64 = 64 * 1024 * 1024;
thread_local! {
    static ACTIVE: RefCell<Option<Probe>> = const { RefCell::new(None) };
}

struct Probe {
    overlap: bool,
    waits: Vec<(u64, Instant, Instant)>,
    expected: u64,
    paced: bool,
    step_bytes: Option<u64>,
    synced: u64,
    fail_next: bool,
    start: Option<Instant>,
    writes: Vec<(Instant, u64)>,
    receiver: Vec<Instant>,
    steps: Vec<(u64, Instant, Instant)>,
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
    observe_with(expected, paced, None, run)
}

pub(in crate::backup) fn observe_stepped<T>(
    expected: u64,
    run: impl FnOnce() -> T,
) -> (T, Progress) {
    observe_with(expected, true, Some(PERIODIC_SYNC_BYTES), run)
}

pub(in crate::backup) fn observe_overlap<T>(
    expected: u64,
    run: impl FnOnce() -> T,
) -> (T, Progress) {
    observe_stepped(expected, || {
        worker::enable();
        run()
    })
}

fn observe_with<T>(
    expected: u64,
    paced: bool,
    step_bytes: Option<u64>,
    run: impl FnOnce() -> T,
) -> (T, Progress) {
    let capacity = expected.div_ceil(COPY_BUFFER_BYTES as u64);
    assert!(capacity <= MAX_MARKS as u64);
    let step_capacity = step_bytes.map_or(0, |step| {
        assert!(step != 0);
        let capacity = expected / step;
        assert!(capacity <= MAX_MARKS as u64);
        capacity as usize
    });
    ACTIVE.with(|cell| {
        assert!(cell.borrow().is_none());
        cell.replace(Some(Probe {
            overlap: false,
            waits: Vec::with_capacity(step_capacity),
            expected,
            paced,
            step_bytes,
            synced: 0,
            fail_next: false,
            start: None,
            writes: Vec::with_capacity(capacity as usize),
            receiver: Vec::with_capacity(4),
            steps: Vec::with_capacity(step_capacity),
        }));
    });
    let _clear = Clear;
    let result = run();
    let probe = ACTIVE.with(|cell| cell.take().unwrap());
    (
        result,
        Progress(probe.writes, probe.receiver, probe.steps, probe.waits),
    )
}

fn delay(previous: Option<Instant>, now: Instant) -> Duration {
    previous.map_or(Duration::ZERO, |t| {
        (t + TICK).saturating_duration_since(now)
    })
}

pub(super) fn before_buffer(total: u64) -> usize {
    ACTIVE.with(|cell| {
        let mut probe = cell.borrow_mut();
        let Some(p) = probe.as_mut() else {
            return COPY_BUFFER_BYTES;
        };
        if p.paced && total < p.expected {
            let wait = delay(p.start, Instant::now());
            if !wait.is_zero() {
                thread::sleep(wait);
            }
            let now = Instant::now();
            assert!(delay(p.start, now).is_zero());
            p.start = Some(now);
        }
        p.step_bytes.map_or(COPY_BUFFER_BYTES, |step| {
            (step - total % step).min(COPY_BUFFER_BYTES as u64) as usize
        })
    })
}

pub(super) fn completed(total: u64) {
    ACTIVE.with(|cell| {
        if let Some(p) = cell.borrow_mut().as_mut() {
            assert!(p.writes.len() < MAX_MARKS && total <= p.expected);
            p.writes.push((Instant::now(), total));
        }
    });
}

pub(super) fn sync_due(total: u64, output: &mut File) -> io::Result<()> {
    ACTIVE.with(|cell| {
        let mut probe = cell.borrow_mut();
        let Some(p) = probe.as_mut() else {
            return Ok(());
        };
        let Some(step) = p.step_bytes else {
            return Ok(());
        };
        if !total.is_multiple_of(step) {
            return Ok(());
        }
        assert_eq!(p.synced + step, total);
        assert!(p.steps.len() < MAX_MARKS && total <= p.expected);
        let injected = std::mem::take(&mut p.fail_next);
        let start = Instant::now();
        let mut result = output.sync_data();
        let end = Instant::now();
        if result.is_ok() && injected {
            result = Err(io::Error::other("injected periodic sync failure"));
        }
        p.steps.push((total, start, end));
        p.synced = total;
        result
    })
}

pub(super) fn inject_next_sync_failure() {
    ACTIVE.with(|cell| {
        let mut probe = cell.borrow_mut();
        let p = probe.as_mut().expect("observe active");
        p.fail_next = true;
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

pub(in crate::backup) struct Progress(
    Vec<(Instant, u64)>,
    Vec<Instant>,
    Vec<(u64, Instant, Instant)>,
    Vec<(u64, Instant, Instant)>,
);

impl Progress {
    pub fn writes(&self) -> &[(Instant, u64)] {
        &self.0
    }

    pub fn waits(&self) -> &[(u64, Instant, Instant)] {
        &self.3
    }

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

    pub fn steps(&self) -> &[(u64, Instant, Instant)] {
        &self.2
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
        vec![],
        vec![],
    );
    assert_eq!(writes.through(t + TICK * 2), 0);
    assert_eq!(writes.through(t + TICK * 5), 130);
    assert_eq!(writes.gap(t, t + TICK * 6), TICK * 3);
    assert_eq!(writes.gap(t + TICK * 2, late), TICK * 5);
    assert_eq!(writes.gap(t, t + TICK * 9), TICK * 4);
    assert_eq!(
        Progress(Vec::new(), vec![], vec![], vec![]).gap(t, late),
        TICK * 10
    );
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

struct Chunks<'a> {
    bytes: &'a [u8],
    max: usize,
    pos: usize,
}

impl<'a> Chunks<'a> {
    fn new(bytes: &'a [u8], max: usize) -> Self {
        Self { bytes, max, pos: 0 }
    }
}

impl std::io::Read for Chunks<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.max.min(buf.len()).min(self.bytes.len() - self.pos);
        buf[..n].copy_from_slice(&self.bytes[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

#[test]
fn plain_observe_never_syncs_even_to_an_unsyncable_sink() {
    let bytes = vec![7u8; 64];
    for paced in [false, true] {
        let mut sink = std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/null")
            .unwrap();
        let (result, trace) = observe(bytes.len() as u64, paced, || {
            super::stream(bytes.as_slice(), u64::MAX, Some(&mut sink))
        });
        assert_eq!(result.unwrap().0, 64);
        assert_eq!(trace.total(), 64);
        assert!(trace.steps().is_empty());
    }
}

#[test]
fn stepped_observe_syncs_each_boundary_and_an_exact_final_multiple() {
    let bytes = vec![3u8; 16];
    let mut file = tempfile::tempfile().unwrap();
    let (result, trace) = observe_with(bytes.len() as u64, true, Some(8), || {
        super::stream(Chunks::new(&bytes, 8), u64::MAX, Some(&mut file))
    });
    assert_eq!(result.unwrap().0, 16);
    assert_eq!(trace.total(), 16);
    assert_eq!(trace.0.len(), 2);
    let steps = trace.steps();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].0, 8);
    assert_eq!(steps[1].0, 16);
    assert!(steps[0].1 <= steps[0].2);
    assert!(steps[1].1 >= steps[0].2);
    assert!(steps[1].1 <= steps[1].2);
    assert_eq!(trace.through(steps[0].1), 8);
    assert_eq!(trace.through(steps[1].1), 16);
    assert!(trace.0[0].0 <= steps[0].1);
    assert!(trace.0[1].0 <= steps[1].1);
}

#[test]
fn short_reads_and_partial_final_chunk_keep_boundary_and_submitted_byte_evidence() {
    let bytes = vec![5u8; 21];
    let mut file = tempfile::tempfile().unwrap();
    let (result, trace) = observe_with(bytes.len() as u64, true, Some(8), || {
        super::stream(Chunks::new(&bytes, 5), u64::MAX, Some(&mut file))
    });
    assert_eq!(result.unwrap().0, 21);
    assert_eq!(trace.total(), 21);
    let steps = trace.steps();
    assert_eq!(steps.iter().map(|s| s.0).collect::<Vec<u64>>(), vec![8, 16]);
    assert_eq!(trace.through(steps[0].1), 8);
    assert_eq!(trace.through(steps[1].1), 16);
    assert_eq!(trace.0.len(), 5);
    assert!(trace.0[1].0 <= steps[0].1);
    assert!(trace.0[3].0 <= steps[1].1);
    assert_eq!(steps.last().unwrap().0, 16);
}

#[test]
fn large_source_reads_are_split_before_each_boundary() {
    let bytes = vec![9u8; 25];
    let mut file = tempfile::tempfile().unwrap();
    let (result, trace) = observe_with(25, true, Some(8), || {
        super::stream(bytes.as_slice(), u64::MAX, Some(&mut file))
    });
    assert_eq!(result.unwrap().0, 25);
    let steps = trace.steps();
    assert_eq!(steps.len(), 3);
    for (n, at, _) in steps {
        assert_eq!(trace.through(*at), *n);
    }
}

#[test]
fn actual_sync_failure_propagates_and_keeps_attempt_evidence() {
    use crate::Error;
    let bytes = vec![1u8; 4];
    let mut sink = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/null")
        .unwrap();
    let (result, trace) = observe_with(4, true, Some(4), || {
        super::stream(bytes.as_slice(), u64::MAX, Some(&mut sink))
    });
    let error = result.unwrap_err();
    assert!(matches!(error, Error::Io(_)), "{error}");
    assert_eq!(trace.total(), 4);
    let steps = trace.steps();
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].0, 4);
    assert!(steps[0].1 <= steps[0].2);
}

#[test]
fn injected_sync_failure_stops_before_remaining_source_is_read() {
    use crate::Error;
    struct FirstChunk {
        sent: bool,
        bytes: [u8; 4],
    }
    impl std::io::Read for FirstChunk {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            assert!(!self.sent, "read continued after periodic sync failure");
            self.sent = true;
            buf[..4].copy_from_slice(&self.bytes);
            Ok(4)
        }
    }
    let mut file = tempfile::tempfile().unwrap();
    let (result, trace) = observe_with(16, true, Some(4), || {
        inject_next_sync_failure();
        super::stream(
            FirstChunk {
                sent: false,
                bytes: [2; 4],
            },
            u64::MAX,
            Some(&mut file),
        )
    });
    let error = result.unwrap_err();
    assert!(matches!(error, Error::Io(_)), "{error}");
    assert_eq!(trace.total(), 4);
    let steps = trace.steps();
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].0, 4);
}

#[test]
fn sync_failure_does_not_publish_and_successful_restore_reads_back() {
    use crate::backup::{BackupOptions, backup, restore};
    use crate::{CommitRequest, Error, Mutation, Operation, Store, StoreOptions};
    use std::fs;
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    let mut store = Store::create(&source, StoreOptions::default()).unwrap();
    for (id, entity, payload) in [("one", "doc/a", "alpha"), ("two", "doc/b", "beta")] {
        store
            .commit(&CommitRequest {
                request_id: id.to_owned(),
                mutations: vec![Mutation {
                    entity: entity.to_owned(),
                    event_time: None,
                    operation: Operation::Put {
                        payload: payload.to_owned(),
                    },
                }],
            })
            .unwrap();
    }
    drop(store);
    let package = temp.path().join("package");
    let report = backup(&source, &package, BackupOptions::default()).unwrap();
    let destination = temp.path().join("restored-failed");
    let step = report.physical_bytes;
    let (result, trace) = observe_with(report.physical_bytes, true, Some(step), || {
        inject_next_sync_failure();
        restore(&package, &destination, BackupOptions::default())
    });
    let error = result.unwrap_err();
    assert!(matches!(error, Error::Io(_)), "{error}");
    assert_eq!(trace.total(), report.physical_bytes);
    let steps = trace.steps();
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].0, report.physical_bytes);
    assert!(!destination.exists());
    assert!(fs::read(destination.join("store.qdb")).is_err());
    for entry in fs::read_dir(temp.path()).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.contains("qoredb-restore"), "leftover staging: {name}");
    }

    let restored = temp.path().join("restored-ok");
    let (result, trace) = observe_with(report.physical_bytes, true, Some(step), || {
        restore(&package, &restored, BackupOptions::default())
    });
    assert_eq!(result.unwrap(), report);
    assert_eq!(trace.total(), report.physical_bytes);
    let steps = trace.steps();
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].0, report.physical_bytes);
    assert_eq!(
        fs::read(restored.join("store.qdb")).unwrap(),
        fs::read(package.join("store.qdb")).unwrap()
    );
}
