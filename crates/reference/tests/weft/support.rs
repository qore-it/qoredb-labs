use qoredb::{Mutation, Operation, TransactionRequest};
use qoredb_reference::next::{
    Cursor, Decision, Engine, INDEX_BANK_BYTES, INDEX_PAIRS_PER_EXTENT, IndexLayout, Pin,
    Submission, Work,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::FileExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub(super) fn put(entity: &str, value: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(-3),
        operation: Operation::Put {
            payload: value.into(),
        },
    }
}

pub(super) fn input(base: &Pin, i: u64) -> Submission {
    let mut mutations = vec![put(&format!("inventory/{i:04}"), &format!("item {i}"))];
    if i.is_multiple_of(3) {
        mutations.push(put(&format!("ledger/{i:04}"), "posted"));
    }
    Submission {
        base: base.clone(),
        request: TransactionRequest {
            request_id: format!("request/{:04}", (i * 503) % 1009),
            conditions: vec![],
            mutations,
        },
    }
}

/// All regular `.bin` files below `dir`, in stable path order.
pub(super) fn bin_paths(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries = match fs::read_dir(&current) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => panic!("read_dir {}: {error}", current.display()),
        };
        for entry in entries {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            if meta.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "bin") {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

pub(super) fn files(dir: &Path) -> usize {
    bin_paths(dir).len()
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct IndexMeasure {
    pub files: usize,
    pub apparent_bytes: u64,
    pub allocated_bytes: u64,
}

/// Count every `.bin` under `root/index` and measure only those files.
pub(super) fn measure_index(root: &Path) -> IndexMeasure {
    let mut out = IndexMeasure::default();
    for path in bin_paths(&root.join("index")) {
        let meta = fs::metadata(&path).unwrap();
        out.files += 1;
        out.apparent_bytes += meta.len();
        out.allocated_bytes += meta.blocks() * 512;
    }
    out
}

/// Offline accounting only, on the uninterrupted run. The reader does
/// not consult either inventory or a "newest generation" heuristic.
pub(super) fn stock(
    root: &Path,
    mode: IndexLayout,
    pairs: u64,
    work: Work,
    measure: IndexMeasure,
) -> Value {
    let live = work.index_frame_bytes - work.index_retired_bytes;
    let count = work.index_writes - work.index_retired;
    assert_eq!(
        work.readback_bytes,
        work.index_readback_bytes + work.control_write_bytes + work.pack_write_bytes
    );
    if matches!(mode, IndexLayout::Loose | IndexLayout::Compact) {
        assert_eq!(measure.files as u64, count);
        assert_eq!(measure.apparent_bytes, live);
        return json!({"live_bytes":live,"live_pages":count});
    }
    assert_eq!(count, pairs);
    assert_eq!(work.index_reused, work.index_retired);
    assert_eq!(work.index_created, extent_count(pairs));
    let mut initialized = 0u64;
    let mut stored = 0;
    for (extent, path) in bin_paths(&root.join("index")).iter().enumerate() {
        let file = fs::File::open(path).unwrap();
        for offset in 0..2 * INDEX_PAIRS_PER_EXTENT {
            let id = (extent as u64) * 2 * INDEX_PAIRS_PER_EXTENT + offset;
            let mut h = [0; 36];
            file.read_exact_at(&mut h, offset * INDEX_BANK_BYTES)
                .unwrap();
            if h == [0; 36] {
                continue;
            }
            assert_eq!(u64::from_le_bytes(h[24..32].try_into().unwrap()), id);
            assert!(id / 2 < pairs);
            let bytes = u32::from_le_bytes(h[32..].try_into().unwrap());
            assert!((1..=INDEX_BANK_BYTES - 36).contains(&u64::from(bytes)));
            initialized += 1;
            stored += u64::from(bytes) + 36;
        }
    }
    let reserved = INDEX_BANK_BYTES * pairs;
    assert!((count..=2 * count).contains(&initialized));
    assert!(live <= reserved && stored >= live && stored - live <= reserved);
    json!({"live_pages":count,"live_bytes":live,"inactive_initialized":initialized-count,
        "inactive_bytes":stored-live,"active_capacity":reserved,"inactive_capacity":reserved,
        "unused_extent_tail":measure.apparent_bytes-2*reserved,
        "offline_header_reads":extent_count(pairs)*2*INDEX_PAIRS_PER_EXTENT})
}

pub(super) fn assert_clean_store(root: &Path) {
    for scratch in ["NEW", "PENDING"] {
        assert!(
            !root.join(scratch).exists(),
            "scratch file {} remains",
            root.join(scratch).display()
        );
    }
    for lane in ["index", "hot", "replica", "online"] {
        let dir = root.join(lane);
        let mut stack = vec![dir.clone()];
        while let Some(current) = stack.pop() {
            let entries = match fs::read_dir(&current) {
                Ok(entries) => entries,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => panic!("read_dir {}: {error}", current.display()),
            };
            for entry in entries {
                let path = entry.unwrap().path();
                let meta = fs::symlink_metadata(&path).unwrap();
                if meta.is_dir() {
                    stack.push(path);
                    continue;
                }
                let name = path.file_name().unwrap().to_string_lossy();
                let binary = path.extension().is_some_and(|ext| ext == "bin");
                assert!(
                    binary || name == "ROLE",
                    "scratch or staged file {}",
                    path.display()
                );
            }
        }
    }
}

pub(super) fn work_value(work: Work) -> Value {
    serde_json::to_value(work).unwrap()
}

pub(super) fn counts(work: Work) -> Value {
    json!({
        "index_reads":work.index_reads,
        "index_writes":work.index_writes,
        "index_syncs":work.index_syncs,
        "index_dir_syncs":work.index_dir_syncs,
        "index_created":work.index_created,
        "index_reused":work.index_reused,
        "index_retired":work.index_retired,
        "directory_syncs":work.directory_syncs,
        "control_syncs":work.control_syncs,
        "pack_syncs":work.pack_syncs,
        "pack_reads":work.pack_reads,
        "pack_writes":work.pack_writes,
        "retired_files":work.retired_files,
        "switches":work.switches,
    })
}

/// Counters that must agree across layouts because they describe logical work,
/// independent of page encoding, extent sharing or physical file layout.
pub(super) fn logical_work(work: Work) -> Value {
    json!({
        "index_reads":work.index_reads,
        "index_writes":work.index_writes,
        "index_retired":work.index_retired,
        "pack_reads":work.pack_reads,
        "pack_writes":work.pack_writes,
        "pack_syncs":work.pack_syncs,
        "switches":work.switches,
    })
}

pub(super) fn scrub(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                if matches!(key.as_str(), "store_id" | "domain" | "branch_id") {
                    *item = json!("<id>");
                } else {
                    scrub(item);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                scrub(item);
            }
        }
        _ => {}
    }
}

pub(super) fn normalized<T: Serialize>(value: &T) -> Value {
    let mut out = serde_json::to_value(value).unwrap();
    scrub(&mut out);
    out
}

/// Decision intent is a hash over the random store ID, so it is not a logical
/// outcome and is excluded after normalizing the store identity.
pub(super) fn decision_value(decision: &Decision) -> Value {
    let mut out = serde_json::to_value(decision).unwrap();
    if let Some(object) = out.as_object_mut() {
        object.remove("intent");
    }
    scrub(&mut out);
    out
}

pub(super) fn decisions_value(rows: &[Decision]) -> Value {
    Value::Array(rows.iter().map(decision_value).collect())
}

pub(super) fn check_replay(db: &mut Engine, mut cursor: Cursor, expected: &[Decision]) -> u64 {
    let mut pages = 0;
    for limit in [1, 7, 2, 31].into_iter().cycle() {
        let rows = db.replay(cursor, limit).unwrap();
        if rows.is_empty() {
            break;
        }
        assert!(rows.len() <= limit);
        let index = cursor.after as usize;
        assert_eq!(&rows, &expected[index..index + rows.len()]);
        cursor.after = rows.last().unwrap().position;
        pages += 1;
        assert!(pages <= expected.len() as u64);
    }
    assert_eq!(cursor.after, expected.len() as u64);
    pages
}

pub(super) fn address_span(mode: IndexLayout, pairs: u64) -> u64 {
    if matches!(mode, IndexLayout::Loose | IndexLayout::Compact) {
        return 0;
    }
    2u64.checked_mul(INDEX_BANK_BYTES)
        .unwrap()
        .checked_mul(pairs)
        .unwrap()
}

pub(super) fn extent_count(pairs: u64) -> u64 {
    pairs.div_ceil(INDEX_PAIRS_PER_EXTENT)
}
