//! Fixtures kept local to the indexed tests: the fused suite's helpers are private.

use std::fs::{self, OpenOptions};
use std::io;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use super::super::FusedStore;
use crate::{
    CommitRequest, Error, Mutation, Operation, Page, PageLimits, Result, Selector, StoreInfo,
    StoreOptions, Transaction, Version,
};

pub(super) const SEED: u64 = 4;
pub(super) const PAGE: u64 = 4096;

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

fn request(id: String, mutations: Vec<Mutation>) -> CommitRequest {
    CommitRequest {
        request_id: id,
        mutations,
    }
}

/// The first entity byte selects the two-unit payload route.
pub(super) fn even_request(index: u64) -> CommitRequest {
    request(
        format!("even-{index:03}"),
        vec![put(
            &format!("b-even-{index:03}"),
            &format!("even-value-{index}"),
            Some(2000 + i64::try_from(index).expect("index fits i64")),
        )],
    )
}

pub(super) fn odd_request(index: u64) -> CommitRequest {
    request(
        format!("odd-{index:03}"),
        vec![put(
            &format!("a-odd-{index:03}"),
            &format!("odd-value-{index}"),
            Some(2000 + i64::try_from(index).expect("index fits i64")),
        )],
    )
}

pub(super) fn cold_request(index: u64) -> CommitRequest {
    if index.is_multiple_of(2) {
        even_request(index)
    } else {
        odd_request(index)
    }
}

pub(super) fn pair(first: u64, second: u64) -> (CommitRequest, CommitRequest) {
    (even_request(first), odd_request(second))
}

pub(super) fn create_indexed(root: &Path) -> FusedStore {
    FusedStore::create_indexed(root, options()).expect("create indexed store")
}

pub(super) fn seed(root: &Path) -> FusedStore {
    let mut store = create_indexed(root);
    for index in 0..SEED {
        store
            .commit(&cold_request(index))
            .expect("seed indexed decision");
    }
    assert_eq!(store.info().expect("seeded info").head, SEED);
    store
}

/// Three replacements: the first two advance the newest anchor and the third
/// moves the older watermark onto the seeded publication.
pub(super) fn seed_rotated(root: &Path) -> FusedStore {
    let mut store = seed(root);
    store.checkpoint().expect("first indexed replacement");
    let (first, second) = pair(40, 41);
    store
        .commit_pair(&first, &second)
        .expect("pair before the second replacement");
    store.checkpoint().expect("second indexed replacement");
    let (first, second) = pair(42, 43);
    store
        .commit_pair(&first, &second)
        .expect("pair before the third replacement");
    store.checkpoint().expect("third indexed replacement");
    assert_eq!(store.state.newest.generation, 3);
    assert_eq!(store.state.floor().through, 6);
    assert_eq!(store.state.tip, 8);
    assert_eq!(store.recovery_work().replayed_records, 0);
    assert!(
        store.checkpoint_work().is_some(),
        "an indexed replacement must report work"
    );
    store
}

/// Rotates every four decisions, so a larger catalog is built without crossing
/// the eight-decision replay bound. The newest pack then preserves pages from
/// the older packs instead of rewriting the whole image.
pub(super) fn seed_shared(root: &Path, transactions: u64) -> FusedStore {
    assert!(
        transactions >= 8 && transactions.is_multiple_of(4),
        "the shared fixture is whole four-decision batches"
    );
    let mut store = create_indexed(root);
    let mut index = 0;
    while index < transactions {
        for pair_index in 0..2u64 {
            let (first, second) = pair(index + 2 * pair_index, index + 2 * pair_index + 1);
            store
                .commit_pair(&first, &second)
                .expect("shared cold batch");
        }
        index += 4;
        store.checkpoint().expect("shared cold rotation");
    }
    store
}

pub(super) fn checkpoint_path(root: &Path, generation: u64) -> PathBuf {
    super::super::super::disk::checkpoint_path(root, generation)
}

pub(super) fn remove_checkpoint(root: &Path, generation: u64) -> io::Result<()> {
    fs::remove_file(checkpoint_path(root, generation))
}

pub(super) fn flip_byte(path: &Path, offset: u64) -> io::Result<()> {
    let file = OpenOptions::new().read(true).write(true).open(path)?;
    let mut byte = [0u8; 1];
    file.read_exact_at(&mut byte, offset)?;
    byte[0] ^= 0xff;
    file.write_all_at(&byte, offset)?;
    file.sync_all()
}

/// Copies a closed root so damage never touches the reference store.
pub(super) fn copy_root(source: &Path, target: &Path) -> io::Result<()> {
    fs::create_dir(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let from = entry.path();
        let to = target.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_root(&from, &to)?;
        } else {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

pub(super) type Point = (String, Selector, Option<Version>);
type FeedRows = Vec<(u64, String, Vec<Version>)>;

#[derive(Debug, Eq, PartialEq)]
pub(super) struct CutView {
    pub sequence: u64,
    pub points: Vec<Point>,
    pub feed: FeedRows,
    pub range: Vec<Version>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Capture {
    pub info: StoreInfo,
    pub head: CutView,
    pub older: Option<CutView>,
}

const ENTITIES: [&str; 9] = [
    "b-even-000",
    "a-odd-001",
    "b-even-002",
    "a-odd-003",
    "b-even-040",
    "a-odd-041",
    "b-even-042",
    "a-odd-043",
    "absent-key",
];

const SELECTORS: [Selector; 5] = [
    Selector::Latest,
    Selector::Oldest,
    Selector::EventTime(1000),
    Selector::EventTime(2000),
    Selector::EventTime(0),
];

pub(super) fn capture_points(store: &FusedStore, sequence: u64, entities: &[String]) -> Vec<Point> {
    let cut = store.pin(Some(sequence)).expect("pin captured cut");
    let mut points = Vec::with_capacity(entities.len() * SELECTORS.len());
    for entity in entities {
        for selector in SELECTORS {
            points.push((
                entity.clone(),
                selector,
                store.point(cut, entity, selector).expect("captured point"),
            ));
        }
    }
    points
}

pub(super) fn capture_cut(store: &FusedStore, sequence: u64) -> CutView {
    let entities: Vec<String> = ENTITIES
        .iter()
        .map(|entity| (*entity).to_string())
        .collect();
    capture_cut_of(store, sequence, &entities)
}

pub(super) fn capture_cut_of(store: &FusedStore, sequence: u64, entities: &[String]) -> CutView {
    let cut = store.pin(Some(sequence)).expect("pin captured cut");
    CutView {
        sequence,
        points: capture_points(store, sequence, entities),
        feed: feed_rows(store, cut).expect("captured feed"),
        range: range_rows(store, cut).expect("captured range"),
    }
}

pub(super) fn capture(store: &FusedStore) -> Capture {
    let info = store.info().expect("capture info");
    Capture {
        info,
        head: capture_cut(store, info.head),
        older: (info.head > 1).then(|| capture_cut(store, info.head / 2)),
    }
}

fn feed_rows(store: &FusedStore, cut: crate::Cut) -> Result<FeedRows> {
    let mut rows = Vec::new();
    let mut after = 0;
    for _ in 0..64 {
        let page: Page<Transaction, u64> = store.feed(cut, after, limits())?;
        for transaction in page.items {
            rows.push((
                transaction.sequence,
                transaction.request_id,
                transaction.events,
            ));
        }
        match page.next {
            Some(next) => {
                assert!(next > after, "feed cursor must advance");
                after = next;
            }
            None => return Ok(rows),
        }
    }
    panic!("feed pagination did not terminate at {}", cut.sequence);
}

fn range_rows(store: &FusedStore, cut: crate::Cut) -> Result<Vec<Version>> {
    let mut versions = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..64 {
        let page: Page<Version, String> = store.range(cut, after.as_deref(), limits())?;
        versions.extend(page.items);
        match page.next {
            Some(next) => after = Some(next),
            None => return Ok(versions),
        }
    }
    panic!("range pagination did not terminate at {}", cut.sequence);
}

pub(super) fn payload(version: &Version) -> &str {
    match &version.operation {
        Operation::Put { payload } | Operation::Restore { payload } => payload,
        Operation::Delete { .. } => panic!("version {} is a tombstone", version.entity),
    }
}

pub(super) fn assert_closed(error: &Error, control: &str) {
    assert!(
        matches!(
            error,
            Error::Corrupt(_)
                | Error::Invalid(_)
                | Error::Storage(_)
                | Error::Io(_)
                | Error::Unsupported(_)
                | Error::FullRepairRequired
                | Error::NeedsRecovery
        ),
        "{control}: expected a closed refusal, got {error:?}"
    );
}

/// A damaged read may refuse; it may never report a different value.
pub(super) enum Probe {
    Exact,
    Refused(Error),
    Hole(String),
}

pub(super) fn probe_against(store: &FusedStore, baseline: &Capture) -> Probe {
    match store.info() {
        Err(error) => return Probe::Refused(error),
        Ok(info) if info != baseline.info => return Probe::Hole("store info changed".into()),
        Ok(_) => {}
    }
    for view in std::iter::once(&baseline.head).chain(baseline.older.iter()) {
        match probe_cut(store, view) {
            Err(error) => return Probe::Refused(error),
            Ok(Err(detail)) => return Probe::Hole(detail.to_string()),
            Ok(Ok(())) => {}
        }
    }
    Probe::Exact
}

fn probe_cut(store: &FusedStore, view: &CutView) -> Result<std::result::Result<(), &'static str>> {
    let cut = store.pin(Some(view.sequence))?;
    for (entity, selector, expected) in &view.points {
        if store.point(cut, entity, *selector)? != *expected {
            return Ok(Err("pinned point changed"));
        }
    }
    if feed_rows(store, cut)? != view.feed {
        return Ok(Err("feed changed"));
    }
    if range_rows(store, cut)? != view.range {
        return Ok(Err("range changed"));
    }
    Ok(Ok(()))
}
