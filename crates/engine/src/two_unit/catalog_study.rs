use std::env;
use std::fs::{self, OpenOptions};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use redb::backends::FileBackend;
use serde::Serialize;

use super::{CATALOG_FILE, Extents, create, open, open_without_full_repair, payload_work};
use crate::{
    CommitRequest, Error, Mutation, Operation, RecoveryMode, Selector, Store, StoreOptions,
    builder, checked_authority_path, schema,
};

mod meter;
use meter::{Meter, Metered, Sample};

const STUDY: &str = "two_unit::catalog_study::catalog_recovery_work";
const CHILD: &str = "QOREDB_CATALOG_STUDY_CHILD";
const ROOT: &str = "QOREDB_CATALOG_STUDY_ROOT";
const FULL: &str = "QOREDB_CATALOG_STUDY_FULL";
const OPTIONS: StoreOptions = StoreOptions {
    cache_bytes: 1024 * 1024,
};
const TAIL: [(&str, &str); 2] = [("alpha", "tail-alpha"), ("beta", "tail-beta")];
const BUDGET: u64 = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Case {
    Clean,
    Dirty,
    Forced,
}

impl Case {
    const ALL: [Self; 3] = [Self::Clean, Self::Dirty, Self::Forced];

    fn name(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::Dirty => "dirty",
            Self::Forced => "forced",
        }
    }

    fn repair_expected(self, mode: RecoveryMode) -> bool {
        self == Self::Forced || (self == Self::Dirty && mode == RecoveryMode::Scan)
    }
}

#[derive(Serialize)]
struct Cell {
    mode: RecoveryMode,
    case: Case,
    cold_transactions: u64,
    tail_head: u64,
    retained_payload_bytes: u64,
    catalog_file_bytes_before_open: u64,
    repair_callbacks: u64,
    open_ns: u128,
    ready_ns: u128,
    open_io: Sample,
    through_ready_io: Sample,
    open_payload_fragments: u64,
    ready_payload_fragments: u64,
}

fn put(entity: &str, payload: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(1),
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}

fn cold_prefix(root: &Path, mode: RecoveryMode, count: u64) {
    let mut store = create(root, OPTIONS, mode).unwrap();
    for n in 0..count {
        store
            .commit(&CommitRequest {
                request_id: format!("cold-{n:06}"),
                mutations: vec![put(&format!("cold-key-{n:06}"), "")],
            })
            .unwrap();
    }
    let info = store.info().unwrap();
    assert_eq!((info.head, info.logical_payload_bytes), (count, 0));
}

fn copy_prefix(source: &Path, dest: &Path) {
    fs::create_dir(dest).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let to = dest.join(entry.file_name());
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            copy_prefix(&entry.path(), &to);
        } else {
            assert!(kind.is_file());
            fs::copy(entry.path(), to).unwrap();
        }
    }
}

fn child(root: &Path, case: Case) {
    let mut store = open(root, OPTIONS).unwrap();
    store
        .commit(&CommitRequest {
            request_id: "fixed-tail".into(),
            mutations: TAIL.map(|(key, value)| put(key, value)).to_vec(),
        })
        .unwrap();
    if case == Case::Forced {
        let info = store.info().unwrap();
        let mut tx = store.begin_write().unwrap();
        tx.set_quick_repair(false);
        schema::write_info(&tx, info).unwrap();
        tx.commit().unwrap();
    }
    if case != Case::Clean {
        std::process::abort();
    }
}

fn prepare(root: &Path, case: Case) {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", STUDY])
        .env(CHILD, case.name())
        .env(ROOT, root)
        .output()
        .unwrap();
    let expected = if case == Case::Clean {
        output.status.success()
    } else {
        output.status.signal() == Some(6)
    };
    assert!(
        expected,
        "{case:?}: {:?}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn measure(root: &Path, count: u64, mode: RecoveryMode, case: Case) -> Cell {
    let catalog_file_bytes_before_open = fs::metadata(root.join(CATALOG_FILE)).unwrap().len();
    assert!(catalog_file_bytes_before_open > 0);
    let meter = Arc::new(Meter::default());
    let callbacks = Arc::new(AtomicU64::new(0));
    let seen = Arc::clone(&callbacks);
    let mut builder = builder(OPTIONS).unwrap();
    builder.set_repair_callback(move |_| {
        seen.fetch_add(1, Relaxed);
    });
    let started = Instant::now();
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(checked_authority_path(root, CATALOG_FILE).unwrap())
        .unwrap();
    let db = builder
        .create_with_backend(Metered {
            file: FileBackend::new(file).unwrap(),
            meter: Arc::clone(&meter),
        })
        .unwrap();
    let info = schema::inspect_layout(&db, true).unwrap();
    assert_eq!(info.recovery_mode, mode);
    let store = Store::from_db(db, mode, Some(Arc::new(Extents::open(root).unwrap())));
    let open_ns = started.elapsed().as_nanos();
    let open_io = meter.sample();
    let open_payload = payload_work(&store).unwrap();
    assert_eq!(open_payload.fragment_opens, 0);

    let cut = store.pin(None).unwrap();
    let first = store
        .point(cut, TAIL[0].0, Selector::Latest)
        .unwrap()
        .unwrap();
    assert_eq!(first.operation.payload(), Some(TAIL[0].1));
    assert_eq!(first.id.transaction, count + 1);
    let ready_ns = started.elapsed().as_nanos();
    let through_ready_io = meter.sample();
    let ready_payload = payload_work(&store).unwrap();
    assert_eq!(ready_payload.fragment_opens, 2);

    let prior = store.pin(Some(count)).unwrap();
    for (key, value) in TAIL {
        assert!(store.point(prior, key, Selector::Latest).unwrap().is_none());
        let version = store.point(cut, key, Selector::Latest).unwrap().unwrap();
        assert_eq!(version.operation.payload(), Some(value));
        assert_eq!(version.id.transaction, count + 1);
    }
    let bytes: u64 = TAIL.iter().map(|(_, payload)| payload.len() as u64).sum();
    assert_eq!(
        (info.head, info.events, info.logical_payload_bytes),
        (count + 1, count + 2, bytes)
    );
    let repair_callbacks = callbacks.load(Relaxed);
    assert_eq!(
        repair_callbacks > 0,
        case.repair_expected(mode),
        "{mode:?} {case:?}"
    );
    Cell {
        mode,
        case,
        cold_transactions: count,
        tail_head: cut.sequence,
        retained_payload_bytes: bytes,
        catalog_file_bytes_before_open,
        repair_callbacks,
        open_ns,
        ready_ns,
        open_io,
        through_ready_io,
        open_payload_fragments: open_payload.fragment_opens,
        ready_payload_fragments: ready_payload.fragment_opens,
    }
}

#[test]
fn catalog_recovery_work() {
    if let Ok(name) = env::var(CHILD) {
        let case = Case::ALL
            .into_iter()
            .find(|case| case.name() == name)
            .unwrap();
        child(&PathBuf::from(env::var_os(ROOT).unwrap()), case);
        return;
    }
    let full = env::var(FULL).as_deref() == Ok("1");
    let sizes: &[u64] = if full { &[16, 256, 1024] } else { &[8] };
    let mut rows = Vec::new();
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for &count in sizes {
            let scratch = tempfile::tempdir().unwrap();
            let prefix = scratch.path().join("prefix");
            cold_prefix(&prefix, mode, count);
            for case in Case::ALL {
                let root = scratch.path().join(case.name());
                copy_prefix(&prefix, &root);
                prepare(&root, case);
                if !full {
                    let admission = scratch.path().join(format!("admission-{}", case.name()));
                    copy_prefix(&root, &admission);
                    let opened = open_without_full_repair(&admission, OPTIONS);
                    if case.repair_expected(mode) {
                        assert!(matches!(opened, Err(Error::FullRepairRequired)));
                    } else {
                        let store = opened.unwrap();
                        assert_eq!(store.pin(None).unwrap().sequence, count + 1);
                    }
                }
                let row = measure(&root, count, mode, case);
                println!("catalog-work {}", serde_json::to_string(&row).unwrap());
                rows.push(row);
            }
        }
        if full {
            for case in Case::ALL {
                let bytes: Vec<u64> = rows
                    .iter()
                    .filter(|row| row.mode == mode && row.case == case)
                    .map(|row| row.through_ready_io.read_bytes)
                    .collect();
                let smallest = bytes[0];
                let largest = *bytes.last().unwrap();
                let max = *bytes.iter().max().unwrap();
                println!(
                    "catalog-screen {}",
                    serde_json::json!({
                        "mode": mode, "case": case, "smallest_read_bytes": smallest,
                        "largest_read_bytes": largest, "max_read_bytes": max,
                        "within_screen": max <= BUDGET && largest <= 2 * smallest,
                    })
                );
            }
        }
    }
}
