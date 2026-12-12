use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use super::super::{FusedStore, lane};
use crate::{
    CommitRequest, Cut, Error, Mutation, Operation, Page, PageLimits, Receipt, Result, Selector,
    Store, StoreInfo, StoreOptions, Transaction, Version,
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

/// One publication that carries both payload routes: even first, odd second.
pub(super) fn pair(first: u64, second: u64) -> (CommitRequest, CommitRequest) {
    (even_request(first), odd_request(second))
}

pub(super) fn lane_path(root: &Path) -> PathBuf {
    lane::path(root)
}

pub(super) fn lane_len(root: &Path) -> u64 {
    fs::metadata(lane_path(root)).map_or(0, |meta| meta.len())
}

pub(super) fn remove_checkpoint(root: &Path, generation: u64) -> io::Result<()> {
    fs::remove_file(super::super::super::disk::checkpoint_path(root, generation))
}

pub(super) fn set_len(root: &Path, len: u64) -> io::Result<()> {
    let file = OpenOptions::new().write(true).open(lane_path(root))?;
    file.set_len(len)?;
    file.sync_all()
}

pub(super) fn flip_byte(root: &Path, offset: u64) -> io::Result<()> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(lane_path(root))?;
    let mut byte = [0u8; 1];
    file.read_exact_at(&mut byte, offset)?;
    byte[0] ^= 0xff;
    file.write_all_at(&byte, offset)?;
    file.sync_all()
}

/// Zeroing a fixed witness page must leave the second copy as the only evidence.
pub(super) fn zero_copy(root: &Path, offset: u64) -> io::Result<()> {
    let file = OpenOptions::new().write(true).open(lane_path(root))?;
    file.write_all_at(&[0u8; PAGE as usize], offset)?;
    file.sync_all()
}

pub(super) fn assert_closed(root: &Path, control: &str) -> Error {
    match FusedStore::open(root, options()) {
        Ok(_) => panic!("{control}: fused store opened after required bytes were damaged"),
        Err(error) => {
            assert!(
                matches!(
                    &error,
                    Error::Corrupt(_)
                        | Error::Invalid(_)
                        | Error::Storage(_)
                        | Error::Io(_)
                        | Error::Unsupported(_)
                ),
                "{control}: expected a closed recovery refusal, got {error:?}"
            );
            error
        }
    }
}

pub(super) fn seed(root: &Path) -> FusedStore {
    let mut store = FusedStore::create(root, options()).expect("create fused store");
    for index in 0..SEED {
        store
            .commit(&cold_request(index))
            .expect("seed cold decision");
    }
    assert_eq!(store.info().expect("seeded info").head, SEED);
    store
}

/// Three replacements: the first two advance the newest anchor and the third
/// moves the older watermark onto the seeded publication, so the replay tail
/// starts non-empty but small.
pub(super) fn seed_rotated(root: &Path) -> FusedStore {
    let mut store = seed(root);
    store.checkpoint().expect("first fused replacement");
    let (first, second) = pair(40, 41);
    store
        .commit_pair(&first, &second)
        .expect("pair before the second replacement");
    store.checkpoint().expect("second fused replacement");
    let (first, second) = pair(42, 43);
    store
        .commit_pair(&first, &second)
        .expect("pair before the third replacement");
    store.checkpoint().expect("third fused replacement");
    assert_eq!(store.state.newest.generation, 3);
    assert_eq!(store.state.floor().through, 6);
    assert_eq!(store.state.tip, 8);
    assert_eq!(store.recovery_work().replayed_records, 0);
    store
}

pub(super) fn seeded_reference(root: &Path) -> Store {
    let mut store = Store::create(root, options()).expect("create one-file reference");
    for index in 0..SEED {
        store.commit(&cold_request(index)).expect("reference seed");
    }
    for (first, second) in [pair(40, 41), pair(42, 43)] {
        store
            .commit(&first)
            .expect("reference pre-replacement pair");
        store
            .commit(&second)
            .expect("reference pre-replacement pair");
    }
    store
}

pub(super) type FeedRow = (u64, String, Vec<Version>);

#[derive(Debug, Eq, PartialEq)]
pub(super) struct CutState {
    pub sequence: u64,
    pub points: Vec<(&'static str, Selector, Option<Version>)>,
    pub feed: Vec<FeedRow>,
    pub range: Vec<Version>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Captured {
    pub info: StoreInfo,
    pub head: CutState,
    pub older: Option<CutState>,
}

const ENTITIES: [&str; 13] = [
    "b-even-000",
    "a-odd-001",
    "b-even-002",
    "a-odd-003",
    "b-even-040",
    "a-odd-041",
    "b-even-042",
    "a-odd-043",
    "b-even-050",
    "a-odd-051",
    "b-even-052",
    "a-odd-053",
    "absent-key",
];

const SELECTORS: [Selector; 5] = [
    Selector::Latest,
    Selector::Oldest,
    Selector::EventTime(1000),
    Selector::EventTime(2000),
    Selector::EventTime(0),
];

#[derive(Clone, Copy)]
pub(super) enum View<'a> {
    Fused(&'a FusedStore),
    Reference(&'a Store),
}
impl View<'_> {
    fn pin(&self, sequence: u64) -> Result<Cut> {
        match self {
            Self::Fused(store) => store.pin(Some(sequence)),
            Self::Reference(store) => store.pin(Some(sequence)),
        }
    }

    fn point(&self, cut: Cut, entity: &str, selector: Selector) -> Result<Option<Version>> {
        match self {
            Self::Fused(store) => store.point(cut, entity, selector),
            Self::Reference(store) => store.point(cut, entity, selector),
        }
    }

    fn range(
        &self,
        cut: Cut,
        after: Option<&str>,
        limits: PageLimits,
    ) -> Result<Page<Version, String>> {
        match self {
            Self::Fused(store) => store.range(cut, after, limits),
            Self::Reference(store) => store.range(cut, after, limits),
        }
    }

    fn feed(&self, cut: Cut, after: u64, limits: PageLimits) -> Result<Page<Transaction, u64>> {
        match self {
            Self::Fused(store) => store.feed(cut, after, limits),
            Self::Reference(store) => store.feed(cut, after, limits),
        }
    }
}

pub(super) fn capture_cut(view: View<'_>, sequence: u64) -> CutState {
    let cut = view.pin(sequence).expect("pin captured cut");
    let mut points = Vec::new();
    for entity in ENTITIES {
        for selector in SELECTORS {
            points.push((
                entity,
                selector,
                view.point(cut, entity, selector).expect("captured point"),
            ));
        }
    }
    CutState {
        sequence,
        points,
        feed: feed_rows(view, cut),
        range: range_rows(view, cut),
    }
}

pub(super) fn capture(store: &FusedStore) -> Captured {
    let info = store.info().expect("capture info");
    Captured {
        info,
        head: capture_cut(View::Fused(store), info.head),
        older: (info.head > 1).then(|| capture_cut(View::Fused(store), info.head / 2)),
    }
}

fn feed_rows(view: View<'_>, cut: Cut) -> Vec<FeedRow> {
    let mut rows = Vec::new();
    let mut after = 0;
    for _ in 0..64 {
        let page = view.feed(cut, after, limits()).expect("feed page");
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
            None => return rows,
        }
    }
    panic!("feed pagination did not terminate at {}", cut.sequence);
}

fn range_rows(view: View<'_>, cut: Cut) -> Vec<Version> {
    let mut versions = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..64 {
        let page = view
            .range(cut, after.as_deref(), limits())
            .expect("range page");
        versions.extend(page.items);
        match page.next {
            Some(next) => after = Some(next),
            None => return versions,
        }
    }
    panic!("range pagination did not terminate at {}", cut.sequence);
}

/// `store_id` is store-local, so the logical head is the comparable contract.
pub(super) fn assert_info_matches(fused: &StoreInfo, reference: &StoreInfo) {
    assert_eq!(fused.head, reference.head, "head mismatch");
    assert_eq!(fused.events, reference.events, "event count mismatch");
    assert_eq!(
        fused.logical_payload_bytes, reference.logical_payload_bytes,
        "logical payload mismatch"
    );
}

pub(super) fn payload(version: &Version) -> &str {
    match &version.operation {
        Operation::Put { payload } | Operation::Restore { payload } => payload,
        Operation::Delete { .. } => panic!("version {} is a tombstone", version.entity),
    }
}

pub(super) struct Tail {
    pub head: u64,
    pub first: u64,
    pub body_offset: u64,
    pub body_end: u64,
    pub payload_bytes: u64,
    pub copies: [u64; 2],
    pub newest: u64,
    pub baseline: Captured,
}

/// Seeds three replacements and one witnessed tail pair, then closes the store
/// so the caller can damage exact lane bytes.
pub(super) fn prepare_tail(root: &Path) -> Tail {
    let mut store = seed_rotated(root);
    let first_sequence = store.state.tip + 1;
    let (first_request, second_request) = pair(60, 61);
    let receipts: [Receipt; 2] = store
        .commit_pair(&first_request, &second_request)
        .expect("tail pair");
    assert_eq!(receipts[0].sequence, first_sequence);
    assert_eq!(receipts[1].sequence, first_sequence + 1);
    let info = store.info().expect("tail info");
    assert_eq!(info.head, first_sequence + 1);
    let floor = store.state.floor().through;
    assert_eq!(floor, 6);

    let witnesses = store.lane.active(floor).expect("tail witnesses");
    assert_eq!(witnesses.len(), 2, "the retained pair and the tail pair");
    let witness = witnesses
        .iter()
        .find(|witness| witness.first == first_sequence)
        .expect("the tail publication must be witnessed");
    let first = witness.first;
    assert_eq!(witness.count(), 2);
    assert_eq!(witness.last(), first_sequence + 1);
    assert_eq!(witness.info.head, first_sequence + 1);
    assert_eq!(witness.anchor, store.state.anchor);

    let body_offset = witness.offset;
    let body_end = witness.end();
    let body_len = witness.body_len();
    let payload_bytes = u64::from(witness.payload_bytes);
    assert!(payload_bytes > 0, "the tail body must carry payload bytes");
    assert_eq!(
        body_end,
        body_offset + body_len,
        "the witness range must be internally consistent"
    );
    assert!(
        body_end <= lane_len(root),
        "the witnessed body must be staged in the lane"
    );

    let copies = [
        lane::witness_offset(first, 0),
        lane::witness_offset(first, 1),
    ];
    assert_ne!(copies[0], copies[1], "two witness copies are required");
    assert_eq!(copies[0] % PAGE, 0, "witness copies are page aligned");
    assert_eq!(copies[1] % PAGE, 0, "witness copies are page aligned");
    assert!(
        copies[1].abs_diff(copies[0]) >= PAGE,
        "the copies must occupy different pages"
    );

    let baseline = capture(&store);
    let newest = store.state.newest.generation;
    drop(store);

    Tail {
        head: info.head,
        first,
        body_offset,
        body_end,
        payload_bytes,
        copies,
        newest,
        baseline,
    }
}

/// Removes any staged lane body and its directory entry for a caller that only
/// needs the closed root.
pub(super) fn remove_lane(root: &Path) -> io::Result<()> {
    fs::remove_file(lane_path(root))?;
    let dir = File::open(root)?;
    dir.sync_all()
}
