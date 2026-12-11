use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use crate::two_unit::{CrashPoint, Unit, extent_path};
use crate::{
    CommitRequest, Cut, Error, Mutation, Operation, PageLimits, RecoveryMode, Selector, Store,
    StoreOptions, Version, VersionId,
};

const CHILD_ENV: &str = "QOREDB_TWO_UNIT_CHILD";
const ROOT_ENV: &str = "QOREDB_TWO_UNIT_ROOT";
const MODE_ENV: &str = "QOREDB_TWO_UNIT_MODE";

pub(super) const MODES: [RecoveryMode; 2] = [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot];

const SELECTORS: [Selector; 7] = [
    Selector::Latest,
    Selector::Oldest,
    Selector::EventTime(100),
    Selector::EventTime(200),
    Selector::EventTime(300),
    Selector::Exact(VersionId {
        transaction: 1,
        ordinal: 0,
    }),
    Selector::Exact(VersionId {
        transaction: 2,
        ordinal: 1,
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

fn put_request(id: &str, rows: &[(&str, &str, Option<i64>)]) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations: rows
            .iter()
            .map(|(entity, payload, event_time)| Mutation {
                entity: (*entity).into(),
                event_time: *event_time,
                operation: Operation::Put {
                    payload: (*payload).into(),
                },
            })
            .collect(),
    }
}

pub(super) fn prior_request() -> CommitRequest {
    put_request(
        "txn-prior",
        &[
            ("alpha", "alpha-v1", Some(100)),
            ("bravo", "bravo-v1", Some(200)),
        ],
    )
}

pub(super) fn crash_request() -> CommitRequest {
    put_request(
        "txn-crash",
        &[
            ("alpha", "alpha-v2", Some(300)),
            ("bravo", "bravo-v2", Some(400)),
        ],
    )
}

pub(super) fn altered_request() -> CommitRequest {
    put_request(
        "txn-crash",
        &[
            ("alpha", "alpha-altered", Some(300)),
            ("bravo", "bravo-v2", Some(400)),
        ],
    )
}

pub(super) fn tombstone_request() -> CommitRequest {
    CommitRequest {
        request_id: "txn-tombstone".into(),
        mutations: vec![
            Mutation {
                entity: "alpha".into(),
                event_time: Some(300),
                operation: Operation::Put {
                    payload: "alpha-v2".into(),
                },
            },
            Mutation {
                entity: "bravo".into(),
                event_time: Some(250),
                operation: Operation::Delete {
                    reason: "removed".into(),
                },
            },
        ],
    }
}

pub(super) fn cold_request(index: usize) -> CommitRequest {
    CommitRequest {
        request_id: format!("cold-{index:04}"),
        mutations: vec![
            Mutation {
                entity: format!("a-cold-{index:05}"),
                event_time: Some(index as i64),
                operation: Operation::Put {
                    payload: format!("cold-alpha-{index:05}"),
                },
            },
            Mutation {
                entity: format!("b-cold-{index:05}"),
                event_time: Some(index as i64 + 1),
                operation: Operation::Put {
                    payload: format!("cold-bravo-{index:05}"),
                },
            },
        ],
    }
}

pub(super) fn tail_request() -> CommitRequest {
    put_request(
        "tail",
        &[
            ("alpha", "tail-alpha", Some(1_000)),
            ("bravo", "tail-bravo", Some(1_001)),
        ],
    )
}

pub(super) fn payload_of(version: &Version) -> &str {
    match &version.operation {
        Operation::Put { payload } | Operation::Restore { payload } => payload,
        Operation::Delete { .. } => panic!("version {} is a tombstone", version.entity),
    }
}

pub(super) fn visible(store: &Store, cut: Cut, entity: &str, selector: Selector) -> Version {
    store
        .point(cut, entity, selector)
        .expect("point query")
        .unwrap_or_else(|| panic!("{entity} is not visible at cut {}", cut.sequence))
}

pub(super) fn extent(root: &Path, unit: Unit, sequence: u64, relocated: bool) -> PathBuf {
    extent_path(root, unit, sequence, relocated)
}

pub(super) fn extent_len(root: &Path, unit: Unit, sequence: u64, relocated: bool) -> u64 {
    std::fs::metadata(extent_path(root, unit, sequence, relocated))
        .map(|meta| meta.len())
        .unwrap_or(0)
}

pub(super) fn extent_exists(root: &Path, unit: Unit, sequence: u64) -> bool {
    extent_path(root, unit, sequence, false).is_file()
}

pub(super) fn present_units(root: &Path, sequence: u64) -> usize {
    usize::from(extent_exists(root, Unit::Even, sequence))
        + usize::from(extent_exists(root, Unit::Odd, sequence))
}

fn mode_name(mode: RecoveryMode) -> &'static str {
    match mode {
        RecoveryMode::Scan => "scan",
        RecoveryMode::AllocatorSnapshot => "snapshot",
    }
}

fn parse_mode(name: &str) -> RecoveryMode {
    match name {
        "scan" => RecoveryMode::Scan,
        "snapshot" => RecoveryMode::AllocatorSnapshot,
        other => panic!("unrecognized child recovery mode {other}"),
    }
}

pub(super) fn child_context() -> Option<(PathBuf, RecoveryMode)> {
    std::env::var_os(CHILD_ENV)?;
    let root = PathBuf::from(std::env::var_os(ROOT_ENV).expect("child root env"));
    let mode = parse_mode(&std::env::var(MODE_ENV).expect("child recovery mode env"));
    Some((root, mode))
}

/// Runs inside the spawned libtest child: seed, arm the real hook, commit.
pub(super) fn run_child(point: CrashPoint, mode: RecoveryMode, root: &Path) -> ! {
    let mut store = crate::two_unit::create(root, options(), mode).expect("create segmented store");
    store
        .commit(&prior_request())
        .expect("seed prior transaction");
    crate::two_unit::arm_crash(point);
    match store.commit(&crash_request()) {
        Ok(_) => panic!("crash point did not abort the child"),
        Err(error) => panic!("commit failed before the crash point: {error}"),
    }
}

fn spawn_child(test: &str, root: &Path, mode: RecoveryMode) -> (ExitStatus, String) {
    let output = Command::new(std::env::current_exe().expect("test executable"))
        .arg("--exact")
        .arg(test)
        .arg("--nocapture")
        .env(CHILD_ENV, "1")
        .env(ROOT_ENV, root)
        .env(MODE_ENV, mode_name(mode))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn libtest crash child");
    let mut log = String::from_utf8_lossy(&output.stdout).into_owned();
    log.push_str(&String::from_utf8_lossy(&output.stderr));
    (output.status, log)
}

fn assert_aborted(status: ExitStatus, test: &str, mode: RecoveryMode, log: &str) {
    assert_eq!(
        status.signal(),
        Some(6),
        "{test} / {mode:?} must die by SIGABRT, status={status:?}, child output:\n{log}"
    );
}

pub(super) fn crash_case(point: CrashPoint, test: &'static str) {
    for mode in MODES {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path().join("store");
        let (status, log) = spawn_child(test, &root, mode);
        assert_aborted(status, test, mode, &log);

        let published = matches!(&point, CrashPoint::AfterPublish);
        let staged = present_units(&root, 2);
        if matches!(&point, CrashPoint::AfterFirstFragment) {
            assert_eq!(
                staged, 1,
                "after the first fragment sync exactly one extent may exist:\n{log}"
            );
        } else {
            assert_eq!(
                staged, 2,
                "both extents must be durable around publication:\n{log}"
            );
        }
        assert_eq!(
            present_units(&root, 1),
            2,
            "prior transaction fragments must remain"
        );
        assert_eq!(present_units(&root, 3), 0, "no third transaction may exist");
        let nonempty = [Unit::Even, Unit::Odd]
            .into_iter()
            .filter(|unit| extent_len(&root, *unit, 2, false) > 0)
            .count();
        assert_eq!(
            nonempty, staged,
            "every staged fragment must contain durable bytes"
        );

        let mut store = crate::two_unit::open(&root, options()).expect("reopen segmented store");
        let info = store.info().expect("info after reopen");
        if published {
            assert_eq!(info.head, 2, "published transaction must be visible");
            assert_eq!(info.events, 4);
            let cut = store.pin(None).expect("pin published cut");
            assert_eq!(
                payload_of(&visible(&store, cut, "alpha", Selector::Latest)),
                "alpha-v2"
            );
            assert_eq!(
                payload_of(&visible(&store, cut, "bravo", Selector::Latest)),
                "bravo-v2"
            );
        } else {
            assert_eq!(info.head, 1, "unpublished transaction must be invisible");
            assert_eq!(info.events, 2);
            let cut = store.pin(None).expect("pin prior cut");
            assert_eq!(cut.sequence, 1);
            assert_eq!(
                payload_of(&visible(&store, cut, "alpha", Selector::Latest)),
                "alpha-v1"
            );
            assert_eq!(
                payload_of(&visible(&store, cut, "bravo", Selector::Latest)),
                "bravo-v1"
            );
        }

        let receipt = store
            .commit(&crash_request())
            .expect("retry the same intent");
        assert_eq!(receipt.sequence, 2, "retry must reuse the next sequence");
        assert_eq!(receipt.events, 2);
        assert_eq!(store.info().expect("info").head, 2);
        assert_eq!(store.info().expect("info").events, 4);
        assert_eq!(
            present_units(&root, 2),
            2,
            "retry must publish both fragments"
        );
        assert_eq!(present_units(&root, 3), 0);

        let again = store
            .commit(&crash_request())
            .expect("retry must stay idempotent");
        assert_eq!(again, receipt, "retry must return the same receipt");
        assert_eq!(store.info().expect("info").head, 2);
        assert_eq!(store.info().expect("info").events, 4);
        assert!(matches!(
            store.commit(&altered_request()),
            Err(Error::RequestConflict)
        ));

        let cut = store.pin(None).expect("pin final cut");
        let alpha = visible(&store, cut, "alpha", Selector::Latest);
        assert_eq!(
            alpha.id,
            VersionId {
                transaction: 2,
                ordinal: 0
            }
        );
        assert_eq!(payload_of(&alpha), "alpha-v2");
        assert_eq!(
            payload_of(&visible(&store, cut, "bravo", Selector::Latest)),
            "bravo-v2"
        );

        reference_parity(&store, &root, mode);
        println!(
            "two-unit crash evidence: test={test} mode={mode:?} staged_extents={staged} published_before_reopen={published} head={} events={} retry_sequence={} idempotent=true",
            store.info().expect("info").head,
            store.info().expect("info").events,
            receipt.sequence
        );
    }
}

pub(super) fn reference_store(
    root: &Path,
    mode: RecoveryMode,
    requests: &[CommitRequest],
) -> Store {
    let reference_root = root
        .parent()
        .expect("store root has parent")
        .join("reference");
    let mut store = Store::create_with_recovery(&reference_root, options(), mode)
        .expect("create reference store");
    for request in requests {
        store.commit(request).expect("reference commit");
    }
    store
}

pub(super) fn reference_parity(recovered: &Store, root: &Path, mode: RecoveryMode) {
    let reference = reference_store(root, mode, &[prior_request(), crash_request()]);
    assert_same_reads(recovered, &reference, 2);
}

pub(super) fn assert_same_reads(actual: &Store, reference: &Store, head: u64) {
    for sequence in 1..=head {
        let actual_cut = actual.pin(Some(sequence)).expect("pin actual cut");
        let reference_cut = reference.pin(Some(sequence)).expect("pin reference cut");
        assert_eq!(actual_cut.sequence, reference_cut.sequence);
        for entity in ["alpha", "bravo", "absent-alpha"] {
            for selector in SELECTORS {
                assert_eq!(
                    actual
                        .point(actual_cut, entity, selector)
                        .expect("actual point"),
                    reference
                        .point(reference_cut, entity, selector)
                        .expect("reference point"),
                    "point mismatch entity={entity} selector={selector:?} at sequence {sequence}"
                );
            }
        }
        assert_eq!(
            range_pages(actual, actual_cut),
            range_pages(reference, reference_cut),
            "range mismatch at sequence {sequence}"
        );
        assert_eq!(
            feed_pages(actual, actual_cut),
            feed_pages(reference, reference_cut),
            "feed mismatch at sequence {sequence}"
        );
        for entity in ["alpha", "bravo"] {
            assert_eq!(
                history_pages(actual, actual_cut, entity),
                history_pages(reference, reference_cut, entity),
                "history mismatch entity={entity} at sequence {sequence}"
            );
        }
    }
}

pub(super) fn range_pages(store: &Store, cut: Cut) -> Vec<(Vec<Version>, Option<String>)> {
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

pub(super) fn history_pages(
    store: &Store,
    cut: Cut,
    entity: &str,
) -> Vec<(Vec<Version>, Option<u64>)> {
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

pub(super) type FeedPage = (Vec<(u64, String, Vec<Version>)>, Option<u64>);

pub(super) fn feed_pages(store: &Store, cut: Cut) -> Vec<FeedPage> {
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
