use std::path::{Path, PathBuf};

use super::super::CheckpointStore;
use super::support::{limits, pack_files};
use crate::{Cut, Selector, Store, StoreInfo, Version};

const ENTITIES: [&str; 7] = [
    "tail-alpha",
    "tail-bravo",
    "cold-a-000000",
    "cold-b-000000",
    "cold-a-000009",
    "cold-b-000009",
    "absent-key",
];

const SELECTORS: [Selector; 5] = [
    Selector::Latest,
    Selector::Oldest,
    Selector::EventTime(1000),
    Selector::EventTime(1001),
    Selector::EventTime(0),
];

pub(super) type FeedRow = (u64, String, Vec<Version>);
pub(super) type AuditRow = (u64, Option<u64>, usize, usize, u64);

#[derive(Debug, Eq, PartialEq)]
pub(super) struct CutState {
    pub sequence: u64,
    pub points: Vec<(&'static str, Selector, Option<Version>)>,
    pub feed: Vec<FeedRow>,
    pub range: Vec<Version>,
    pub audit: Vec<AuditRow>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Captured {
    pub info: StoreInfo,
    pub head: CutState,
    pub older: Option<CutState>,
    pub packs: Vec<PathBuf>,
}

pub(super) fn capture(store: &CheckpointStore, root: &Path) -> Captured {
    let info = store.info().expect("capture info");
    let head = capture_cut(store, info.head);
    let older = if info.head > 1 {
        Some(capture_cut(store, info.head / 2))
    } else {
        None
    };
    Captured {
        info,
        head,
        older,
        packs: pack_files(root),
    }
}

pub(super) fn capture_cut(store: &CheckpointStore, sequence: u64) -> CutState {
    let cut = store.pin(Some(sequence)).expect("pin captured cut");
    let mut points = Vec::new();
    for entity in ENTITIES {
        for selector in SELECTORS {
            points.push((
                entity,
                selector,
                store.point(cut, entity, selector).expect("captured point"),
            ));
        }
    }
    CutState {
        sequence,
        points,
        feed: feed_rows(store, cut),
        range: range_rows(store, cut),
        audit: audit_rows(store, cut),
    }
}

pub(super) fn feed_rows(store: &CheckpointStore, cut: Cut) -> Vec<FeedRow> {
    let mut rows = Vec::new();
    let mut after = 0;
    for _ in 0..64 {
        let page = store.feed(cut, after, limits()).expect("feed page");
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

pub(super) fn range_rows(store: &CheckpointStore, cut: Cut) -> Vec<Version> {
    let mut versions = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..64 {
        let page = store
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

pub(super) fn audit_rows(store: &CheckpointStore, cut: Cut) -> Vec<AuditRow> {
    let mut rows = Vec::new();
    let mut after = 0;
    for _ in 0..64 {
        let page = store.audit_page(cut, after, limits()).expect("audit page");
        rows.push((
            page.after,
            page.next,
            page.transactions,
            page.events,
            page.logical_payload_bytes,
        ));
        match page.next {
            Some(next) => after = next,
            None => return rows,
        }
    }
    panic!("audit pagination did not terminate at {}", cut.sequence);
}

fn store_cut(store: &Store, sequence: u64) -> CutState {
    let cut = store.pin(Some(sequence)).expect("pin reference cut");
    let mut points = Vec::new();
    for entity in ENTITIES {
        for selector in SELECTORS {
            points.push((
                entity,
                selector,
                store.point(cut, entity, selector).expect("reference point"),
            ));
        }
    }
    let mut feed = Vec::new();
    let mut after = 0;
    for _ in 0..64 {
        let page = store.feed(cut, after, limits()).expect("reference feed");
        for transaction in page.items {
            feed.push((
                transaction.sequence,
                transaction.request_id,
                transaction.events,
            ));
        }
        match page.next {
            Some(next) => after = next,
            None => break,
        }
    }
    let mut range = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..64 {
        let page = store
            .range(cut, after.as_deref(), limits())
            .expect("reference range");
        range.extend(page.items);
        match page.next {
            Some(next) => after = Some(next),
            None => break,
        }
    }
    let mut audit = Vec::new();
    let mut after = 0;
    for _ in 0..64 {
        let page = store
            .audit_page(cut, after, limits())
            .expect("reference audit");
        audit.push((
            page.after,
            page.next,
            page.transactions,
            page.events,
            page.logical_payload_bytes,
        ));
        match page.next {
            Some(next) => after = next,
            None => break,
        }
    }
    CutState {
        sequence,
        points,
        feed,
        range,
        audit,
    }
}

/// Compares the checkpoint-backed logical view with a plain one-file store.
pub(super) fn assert_against_reference(actual: &CheckpointStore, reference: &Store, head: u64) {
    let actual_info = actual.info().expect("actual info");
    let reference_info = reference.info().expect("reference info");
    assert_eq!(actual_info.head, reference_info.head, "head mismatch");
    assert_eq!(
        actual_info.events, reference_info.events,
        "event count mismatch"
    );
    assert_eq!(
        actual_info.logical_payload_bytes, reference_info.logical_payload_bytes,
        "logical payload mismatch"
    );
    for sequence in [head, head / 2] {
        assert_eq!(
            capture_cut(actual, sequence),
            store_cut(reference, sequence),
            "pinned reads differ at sequence {sequence}"
        );
    }
}
