//! Shared fixture for the packed-unit publication tests.

use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use redb::ReadTransaction;

use crate::schema::FRAMES;
use crate::two_unit::{CrashPoint, Extents, Locator, Piece, Unit, create, open};
use crate::{
    CommitRequest, Cut, Mutation, Operation, PageLimits, Receipt, RecoveryMode, Selector, Store,
    StoreInfo, StoreOptions, Version, VersionId,
};

pub(super) const HEAD: u64 = 4;
pub(super) const FIRST: u64 = 1;
pub(super) const LAST: u64 = 2;
pub(super) const MOVED: u64 = 2;
pub(super) const MODES: [RecoveryMode; 2] = [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot];

const CHILD: &str = "QOREDB_PACK_CHILD";
const ROOT: &str = "QOREDB_PACK_ROOT";
const OP: &str = "QOREDB_PACK_OP";
const POINT: &str = "QOREDB_PACK_POINT";

const SELECTORS: [Selector; 6] = [
    Selector::Latest,
    Selector::Oldest,
    Selector::EventTime(100),
    Selector::EventTime(200),
    Selector::EventTime(400),
    Selector::Exact(VersionId {
        transaction: 1,
        ordinal: 0,
    }),
];

pub(super) fn options() -> StoreOptions {
    StoreOptions {
        cache_bytes: 8 * 1024 * 1024,
    }
}

pub(super) fn single_row_page() -> PageLimits {
    PageLimits {
        rows: 1,
        bytes: 1024 * 1024,
        examined: 1024,
    }
}

fn put(entity: &str, payload: String, event_time: i64) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(event_time),
        operation: Operation::Put { payload },
    }
}

/// Four transactions: 1..=2 carry both routed units and form the pack range;
/// 3..=4 stay untouched behind the packed interval.
pub(super) fn requests() -> Vec<CommitRequest> {
    (1..=HEAD)
        .map(|sequence| CommitRequest {
            request_id: format!("pack-txn-{sequence:02}"),
            mutations: vec![
                put(
                    "alpha",
                    format!("alpha-{sequence:02}"),
                    sequence as i64 * 100,
                ),
                put(
                    "bravo",
                    format!("bravo-{sequence:02}"),
                    sequence as i64 * 100 + 1,
                ),
            ],
        })
        .collect()
}

pub(super) struct Baseline {
    pub info: StoreInfo,
    pub requests: Vec<CommitRequest>,
    pub receipts: Vec<Receipt>,
}

pub(super) fn seed(root: &Path, mode: RecoveryMode) -> Baseline {
    let mut store = create(root, options(), mode).expect("create packed fixture store");
    let requests = requests();
    let receipts = requests
        .iter()
        .map(|request| store.commit(request).expect("fixture commit"))
        .collect();
    let info = store.info().expect("fixture info");
    Baseline {
        info,
        requests,
        receipts,
    }
}

pub(super) fn reopen(root: &Path) -> Store {
    open(root, options()).expect("reopen packed fixture store")
}

pub(super) fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("create copy root");
    for entry in std::fs::read_dir(from).expect("read source root") {
        let entry = entry.expect("directory entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("entry type").is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).expect("copy store file");
        }
    }
}

pub(super) struct Layout {
    pub info: StoreInfo,
    pub locators: Vec<Vec<u8>>,
}

/// Captures the durable locators for transactions 1..=2 at the pinned head.
pub(super) fn capture(root: &Path) -> Layout {
    let store = reopen(root);
    let cut = store.pin(None).expect("pin fixture head");
    let info = store.info().expect("fixture info");
    let locators = (FIRST..=LAST)
        .map(|sequence| locator_at(&store, cut, sequence))
        .collect();
    Layout { info, locators }
}

pub(super) fn locator_at(store: &Store, cut: Cut, sequence: u64) -> Vec<u8> {
    let snapshot = crate::read::snapshot_at(&store.db, cut).expect("catalog snapshot");
    locator_raw(&snapshot, sequence)
}

pub(super) fn locator_raw(snapshot: &ReadTransaction, sequence: u64) -> Vec<u8> {
    let frames = snapshot.open_table(FRAMES).expect("frames table");
    frames
        .get(sequence)
        .expect("frames lookup")
        .expect("published locator")
        .value()
        .to_vec()
}

pub(super) fn piece_in(snapshot: &ReadTransaction, sequence: u64, unit: Unit) -> Piece {
    let locator = Locator::parse(&locator_raw(snapshot, sequence)).expect("parse locator");
    locator.pieces[unit.index()].expect("transaction has this unit")
}

pub(super) fn piece_at(store: &Store, cut: Cut, sequence: u64, unit: Unit) -> Piece {
    let snapshot = crate::read::snapshot_at(&store.db, cut).expect("catalog snapshot");
    piece_in(&snapshot, sequence, unit)
}

pub(super) fn piece_of(raw: &[u8], unit: Unit) -> Piece {
    Locator::parse(raw).expect("parse locator").pieces[unit.index()].expect("unit piece")
}

pub(super) fn pack(root: &Path, unit: Unit, relocated: bool) -> PathBuf {
    crate::two_unit::packs::pack_path(root, unit, FIRST, LAST, relocated)
}

pub(super) fn loose(root: &Path, unit: Unit, sequence: u64) -> PathBuf {
    crate::two_unit::extent_path(root, unit, sequence, false)
}

pub(super) fn file_bytes(path: &Path) -> Vec<u8> {
    std::fs::read(path).expect("read placement file")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ChildOp {
    Seal,
    Relocate,
}

impl ChildOp {
    fn name(self) -> &'static str {
        match self {
            Self::Seal => "seal",
            Self::Relocate => "relocate",
        }
    }

    fn parse(name: &str) -> Self {
        match name {
            "seal" => Self::Seal,
            "relocate" => Self::Relocate,
            other => panic!("unrecognized pack child operation {other}"),
        }
    }
}

pub(super) struct ChildContext {
    pub root: PathBuf,
    pub op: ChildOp,
    pub point: CrashPoint,
}

fn parse_point(name: &str) -> CrashPoint {
    match name {
        "before" => CrashPoint::BeforePublish,
        "after" => CrashPoint::AfterPublish,
        other => panic!("unrecognized pack crash point {other}"),
    }
}

fn point_name(point: CrashPoint) -> &'static str {
    match point {
        CrashPoint::BeforePublish => "before",
        CrashPoint::AfterPublish => "after",
        CrashPoint::AfterFirstFragment => "fragment",
    }
}

pub(super) fn point_label(point: CrashPoint) -> &'static str {
    point_name(point)
}

pub(super) fn child_context() -> Option<ChildContext> {
    std::env::var_os(CHILD)?;
    Some(ChildContext {
        root: PathBuf::from(std::env::var_os(ROOT).expect("child root env")),
        op: ChildOp::parse(&std::env::var(OP).expect("child operation env")),
        point: parse_point(&std::env::var(POINT).expect("child crash point env")),
    })
}

/// Runs inside the spawned libtest child and must die by the real abort hook.
pub(super) fn run_child(context: ChildContext) -> ! {
    let mut store = reopen(&context.root);
    crate::two_unit::arm_crash(context.point);
    let outcome = match context.op {
        ChildOp::Seal => crate::two_unit::seal(&mut store, FIRST, LAST, Unit::Odd),
        ChildOp::Relocate => crate::two_unit::relocate(&mut store, MOVED, Unit::Odd),
    };
    match outcome {
        Ok(value) => panic!(
            "{:?} completed with {value} instead of aborting at {}",
            context.op,
            point_label(context.point)
        ),
        Err(error) => panic!(
            "{:?} failed before the crash point at {}: {error:?}",
            context.op,
            point_label(context.point)
        ),
    }
}

pub(super) fn spawn_crash(
    test: &str,
    root: &Path,
    op: ChildOp,
    point: CrashPoint,
) -> (ExitStatus, String) {
    let output = Command::new(std::env::current_exe().expect("test executable"))
        .arg("--exact")
        .arg(test)
        .arg("--nocapture")
        .env(CHILD, "1")
        .env(ROOT, root)
        .env(OP, op.name())
        .env(POINT, point_name(point))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn pack crash child");
    let mut log = String::from_utf8_lossy(&output.stdout).into_owned();
    log.push_str(&String::from_utf8_lossy(&output.stderr));
    (output.status, log)
}

pub(super) fn assert_aborted(
    status: ExitStatus,
    test: &str,
    op: ChildOp,
    point: CrashPoint,
    log: &str,
) {
    assert_eq!(
        status.signal(),
        Some(6),
        "{test} / {op:?} / {} must die by SIGABRT, status={status:?}, child output:\n{log}",
        point_label(point)
    );
}

pub(super) fn reference(root: &Path, mode: RecoveryMode, requests: &[CommitRequest]) -> Store {
    let mut store =
        Store::create_with_recovery(root, options(), mode).expect("create reference store");
    for request in requests {
        store.commit(request).expect("reference commit");
    }
    store
}

pub(super) fn assert_info(actual: &StoreInfo, baseline: &StoreInfo) {
    assert_eq!(actual.store_id, baseline.store_id, "store identity changed");
    assert_eq!(actual.head, baseline.head, "logical head changed");
    assert_eq!(actual.events, baseline.events, "event count changed");
    assert_eq!(
        actual.logical_payload_bytes, baseline.logical_payload_bytes,
        "logical payload bytes changed"
    );
    assert_eq!(actual.recovery_mode, baseline.recovery_mode);
}

pub(super) fn assert_reads(actual: &Store, reference: &Store, head: u64) {
    for sequence in 1..=head {
        let actual_cut = actual.pin(Some(sequence)).expect("actual cut");
        let reference_cut = reference.pin(Some(sequence)).expect("reference cut");
        for entity in ["alpha", "bravo", "absent-alpha"] {
            for selector in SELECTORS {
                assert_eq!(
                    actual
                        .point(actual_cut, entity, selector)
                        .expect("actual point"),
                    reference
                        .point(reference_cut, entity, selector)
                        .expect("reference point"),
                    "point mismatch entity={entity} selector={selector:?} cut={sequence}"
                );
            }
        }
        assert_eq!(
            range_pages(actual, actual_cut),
            range_pages(reference, reference_cut),
            "range mismatch at cut {sequence}"
        );
        assert_eq!(
            feed_pages(actual, actual_cut),
            feed_pages(reference, reference_cut),
            "feed mismatch at cut {sequence}"
        );
        for entity in ["alpha", "bravo"] {
            assert_eq!(
                history_pages(actual, actual_cut, entity),
                history_pages(reference, reference_cut, entity),
                "history mismatch entity={entity} at cut {sequence}"
            );
        }
    }
}

pub(super) fn assert_snapshot_feed_matches(
    snapshot: &ReadTransaction,
    extents: &Extents,
    cut: Cut,
    store: &Store,
) {
    let pinned =
        crate::read::feed_snapshot(snapshot, Some(extents), None, cut, 0, single_row_page())
            .expect("snapshot feed");
    let current = store.feed(cut, 0, single_row_page()).expect("current feed");
    assert_eq!(
        pinned.items, current.items,
        "snapshot feed differs from the live layout at cut {}",
        cut.sequence
    );
    assert_eq!(pinned.next, current.next);
}

pub(super) fn assert_audit(actual: &Store, reference: &Store, head: u64) {
    for sequence in 1..=head {
        let actual_cut = actual.pin(Some(sequence)).expect("actual cut");
        let reference_cut = reference.pin(Some(sequence)).expect("reference cut");
        let actual_page = actual
            .audit_page(actual_cut, 0, PageLimits::default())
            .expect("actual audit");
        let reference_page = reference
            .audit_page(reference_cut, 0, PageLimits::default())
            .expect("reference audit");
        assert_eq!(
            actual_page.transactions, reference_page.transactions,
            "audit transaction count at cut {sequence}"
        );
        assert_eq!(
            actual_page.events, reference_page.events,
            "audit event count at cut {sequence}"
        );
        assert_eq!(
            actual_page.logical_payload_bytes, reference_page.logical_payload_bytes,
            "audit logical bytes at cut {sequence}"
        );
        assert_eq!(
            actual_page.next, reference_page.next,
            "audit pagination at cut {sequence}"
        );
    }
}

fn range_pages(store: &Store, cut: Cut) -> Vec<(Vec<Version>, Option<String>)> {
    let mut pages = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..32 {
        let page = store
            .range(cut, after.as_deref(), single_row_page())
            .expect("range page");
        let next = page.next.clone();
        pages.push((page.items, next.clone()));
        match next {
            Some(cursor) => after = Some(cursor),
            None => return pages,
        }
    }
    panic!("range pagination did not terminate at {}", cut.sequence);
}

type FeedRow = (u64, String, Vec<Version>);

fn feed_pages(store: &Store, cut: Cut) -> Vec<(Vec<FeedRow>, Option<u64>)> {
    let mut pages = Vec::new();
    let mut after = 0;
    for _ in 0..32 {
        let page = store
            .feed(cut, after, single_row_page())
            .expect("feed page");
        let next = page.next;
        let rows = page
            .items
            .iter()
            .map(|transaction| {
                (
                    transaction.sequence,
                    transaction.request_id.clone(),
                    transaction.events.clone(),
                )
            })
            .collect();
        pages.push((rows, next));
        match next {
            Some(cursor) => after = cursor,
            None => return pages,
        }
    }
    panic!("feed pagination did not terminate at {}", cut.sequence);
}

fn history_pages(store: &Store, cut: Cut, entity: &str) -> Vec<(Vec<Version>, Option<u64>)> {
    let mut pages = Vec::new();
    let mut after = 0;
    for _ in 0..32 {
        let page = store
            .history(cut, entity, after, single_row_page())
            .expect("history page");
        let next = page.next;
        pages.push((page.items, next));
        match next {
            Some(cursor) => after = cursor,
            None => return pages,
        }
    }
    panic!("history pagination did not terminate at {}", cut.sequence);
}

pub(super) fn payload_of(version: &Version) -> &str {
    match &version.operation {
        Operation::Put { payload } | Operation::Restore { payload } => payload,
        Operation::Delete { .. } => panic!("version {} is a tombstone", version.entity),
    }
}
