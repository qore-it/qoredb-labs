use std::fs;
use std::path::{Path, PathBuf};

use crate::two_unit::Unit;
use crate::{
    CommitRequest, Cut, Mutation, Operation, PageLimits, Receipt, Selector, Store, StoreOptions,
    Version,
};

use super::super::{CheckpointStore, create_seeded};

pub(super) const SEED_COUNT: u64 = 10;
pub(super) const TAIL_COMMITS: u64 = 3;
/// One journal record each for seal, relocate and the three fixed commits.
pub(super) const TAIL_DECISIONS: u64 = 5;
pub(super) const CHECKPOINT_BUDGET_BYTES: u64 = 256 * 1024;

pub(super) fn options() -> StoreOptions {
    StoreOptions {
        cache_bytes: 8 * 1024 * 1024,
    }
}

pub(super) fn limits() -> PageLimits {
    PageLimits {
        rows: 128,
        bytes: 4 * 1024 * 1024,
        examined: 256,
    }
}

fn put(entity: &str, payload: &str, event_time: Option<i64>) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time,
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}

fn delete(entity: &str, reason: &str, event_time: Option<i64>) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time,
        operation: Operation::Delete {
            reason: reason.into(),
        },
    }
}

fn request(id: String, mutations: Vec<Mutation>) -> CommitRequest {
    CommitRequest {
        request_id: id,
        mutations,
    }
}

pub(super) fn cold_request(index: u64) -> CommitRequest {
    request(
        format!("cold-{index:06}"),
        vec![
            put(&format!("cold-a-{index:06}"), "", None),
            put(&format!("cold-b-{index:06}"), "", None),
        ],
    )
}

pub(super) fn tail_alpha() -> CommitRequest {
    request(
        "tail-alpha".into(),
        vec![put("tail-alpha", "alpha", Some(1000))],
    )
}

pub(super) fn tail_bravo() -> CommitRequest {
    request(
        "tail-bravo".into(),
        vec![put("tail-bravo", "bravo", Some(1001))],
    )
}

pub(super) fn tail_tombstone() -> CommitRequest {
    request(
        "tail-tombstone".into(),
        vec![delete("tail-bravo", "removed", Some(1002))],
    )
}

pub(super) fn pre_request() -> CommitRequest {
    request(
        "pre-checkpoint".into(),
        vec![put("pre-key", "pre-value", Some(2000))],
    )
}

pub(super) fn crash_request() -> CommitRequest {
    request(
        "crash-tip".into(),
        vec![
            put("crash-alpha", "crash-v1", Some(3000)),
            put("crash-bravo", "crash-v2", Some(3001)),
        ],
    )
}

pub(super) fn cap_request(index: u64) -> CommitRequest {
    request(
        format!("cap-{index:02}"),
        vec![put(
            &format!("cap-key-{index:02}"),
            &format!("v{index}"),
            None,
        )],
    )
}

/// Seeds a closed two-unit base: the cold prefix lives entirely in generation
/// zero, so the journal starts without a long record tail.
pub(super) fn seed(root: &Path, count: u64) -> CheckpointStore {
    let store = create_seeded(root, options(), |store| {
        for index in 0..count {
            store.commit(&cold_request(index))?;
        }
        Ok(())
    })
    .expect("create seeded checkpoint store");
    assert!(
        checkpoint_path(root, 0).is_file(),
        "generation zero must exist after seeding"
    );
    store
}

pub(super) struct SeededTail {
    pub store: CheckpointStore,
    pub cold_head: u64,
    pub head: u64,
    pub receipts: [Receipt; 3],
}

/// Seals a cold range, moves its actual pack, commits the fixed tail and
/// publishes a checkpoint over it.
pub(super) fn seed_tail(root: &Path, count: u64) -> SeededTail {
    let mut store = seed(root, count);
    let cold_head = store.info().expect("seeded info").head;
    assert_eq!(cold_head, count);
    let initial = store.recovery_work();
    assert_eq!(initial.checkpoint_generation, 0);
    assert_eq!(initial.newest_generation, 0);
    assert_eq!(initial.replayed_records, 0);
    assert!(
        store.seal(2, 9, Unit::Odd).expect("seal the cold range"),
        "the cold range must publish its pack"
    );
    assert!(
        store
            .relocate(3, Unit::Odd)
            .expect("relocate the sealed pack"),
        "the sealed pack must move"
    );
    let receipts = [
        store.commit(&tail_alpha()).expect("tail alpha"),
        store.commit(&tail_bravo()).expect("tail bravo"),
        store.commit(&tail_tombstone()).expect("tail tombstone"),
    ];
    let head = store.info().expect("tail info").head;
    assert_eq!(head, count + TAIL_COMMITS);
    store
        .checkpoint()
        .expect("publish a checkpoint over the tail");
    assert_eq!(
        store.info().expect("post checkpoint info").head,
        head,
        "checkpoint creation must not advance the journal decision"
    );
    drop(store);

    let store = CheckpointStore::open(root, options()).expect("reopen at the newest checkpoint");
    let work = store.recovery_work();
    assert_eq!(
        work.checkpoint_generation, 1,
        "first generation is zero and rotation increments"
    );
    assert_eq!(work.newest_generation, 1);
    assert_eq!(work.replayed_records, 0);
    SeededTail {
        store,
        cold_head,
        head,
        receipts,
    }
}

pub(super) fn checkpoint_path(root: &Path, generation: u64) -> PathBuf {
    super::super::disk::checkpoint_path(root, generation)
}

pub(super) fn delta_path(root: &Path, index: u64) -> PathBuf {
    super::super::disk::delta_path(root, index)
}

pub(super) fn checkpoint_len(root: &Path, generation: u64) -> u64 {
    fs::metadata(checkpoint_path(root, generation))
        .map(|meta| meta.len())
        .unwrap_or(0)
}

/// Locates journal deltas through the owned helper, with a name scan as a
/// layout-independent fallback.
pub(super) fn delta_paths(root: &Path, head: u64) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for index in 0..=head.saturating_add(64) {
        let path = delta_path(root, index);
        if path.is_file() {
            found.push(path);
        }
    }
    if found.is_empty()
        && let Ok(entries) = fs::read_dir(root)
    {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.contains("delta"))
            {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

fn collect_files(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, files);
        } else {
            files.push(path);
        }
    }
}

/// Pack placements live with the storage payloads under `<root>/units`.
pub(super) fn pack_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    collect_files(&root.join("units"), &mut files);
    files.retain(|path| path.extension().is_some_and(|extension| extension == "qpk"));
    files.sort();
    files
}

pub(super) fn payload(version: &Version) -> &str {
    match &version.operation {
        Operation::Put { payload } | Operation::Restore { payload } => payload,
        Operation::Delete { .. } => panic!("version {} is a tombstone", version.entity),
    }
}

pub(super) fn visible(
    store: &CheckpointStore,
    cut: Cut,
    entity: &str,
    selector: Selector,
) -> Version {
    store
        .point(cut, entity, selector)
        .expect("point query")
        .unwrap_or_else(|| panic!("{entity} is not visible at cut {}", cut.sequence))
}

pub(super) fn reference(root: &Path, count: u64) -> Store {
    let mut store = Store::create(root, options()).expect("create one-file reference");
    for index in 0..count {
        store.commit(&cold_request(index)).expect("cold reference");
    }
    for request in [tail_alpha(), tail_bravo(), tail_tombstone()] {
        store.commit(&request).expect("tail reference");
    }
    store
}
