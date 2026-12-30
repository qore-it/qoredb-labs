//! Controls: rollover flat rewrite, renewal-003 keyed guards and collector models.

use super::codec::{put_str, put_varint};
use super::tree::LeafEntry;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize)]
pub struct UpdateEvent {
    pub revision: u64,
    pub superseded: Vec<PageEvent>,
    pub created: Vec<PageEvent>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PageEvent {
    pub path: String,
    pub bytes: u64,
    pub revision: u64,
}

pub fn flat_selector_bytes(entries: &[LeafEntry], revision: u64, domain: &str) -> u64 {
    let mut out = b"PLFLAT".to_vec();
    put_str(domain, &mut out);
    put_varint(revision as u128, &mut out);
    put_varint(entries.len() as u128, &mut out);
    for entry in entries {
        put_varint(entry.segment.0, &mut out);
        out.push(entry.format as u8);
        put_str(&entry.path, &mut out);
        out.extend_from_slice(&entry.digest);
        put_varint(entry.bytes as u128, &mut out);
        put_varint(entry.records as u128, &mut out);
    }
    out.len() as u64
}

pub fn unit_data_bytes(entries: &[LeafEntry]) -> u64 {
    entries.iter().map(|entry| entry.bytes).sum()
}

pub fn collector_controls(events: &[UpdateEvent], reader_spans: &[(u64, u64)]) -> Value {
    let mut all_created: BTreeMap<String, u64> = BTreeMap::new();
    let mut superseded_count = 0u64;
    let mut superseded_bytes = 0u64;
    let mut current: BTreeSet<String> = BTreeSet::new();
    let mut never: BTreeSet<String> = BTreeSet::new();
    let mut oldest_pending: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let mut oldest_deleted: BTreeSet<String> = BTreeSet::new();
    let mut oldest_peak_deferred = 0u64;
    let mut oldest_peak_deferred_bytes = 0u64;
    for event in events {
        for page in &event.created {
            all_created.insert(page.path.clone(), page.bytes);
            never.insert(page.path.clone());
            current.insert(page.path.clone());
        }
        for page in &event.superseded {
            current.remove(&page.path);
            superseded_count += 1;
            superseded_bytes += page.bytes;
            never.insert(page.path.clone());
            let active_oldest = reader_spans
                .iter()
                .filter(|(start, end)| *start < event.revision && *end >= event.revision)
                .map(|(start, _)| *start)
                .min();
            if active_oldest.is_some() {
                oldest_pending.insert(page.path.clone(), (page.bytes, event.revision));
                let pages = oldest_pending.len() as u64;
                let bytes: u64 = oldest_pending.values().map(|(b, _)| *b).sum();
                oldest_peak_deferred = oldest_peak_deferred.max(pages);
                oldest_peak_deferred_bytes = oldest_peak_deferred_bytes.max(bytes);
            } else {
                oldest_deleted.insert(page.path.clone());
            }
        }
        if reader_spans.iter().all(|(_, end)| *end < event.revision) {
            for (path, _) in std::mem::take(&mut oldest_pending) {
                oldest_deleted.insert(path);
            }
        }
    }
    let freed_while_stalled = oldest_deleted.len() as u64;
    // Release all physical readers after the final update.
    for (path, _) in std::mem::take(&mut oldest_pending) {
        oldest_deleted.insert(path);
    }
    let freed_after_release = oldest_deleted.len() as u64 - freed_while_stalled;
    let never_pages = never.len() as u64;
    let never_bytes: u64 = never.iter().map(|path| all_created[path]).sum();
    let oldest_retained: BTreeSet<String> = all_created
        .keys()
        .filter(|path| !oldest_deleted.contains(*path))
        .cloned()
        .collect();
    let oldest_bytes: u64 = oldest_retained.iter().map(|path| all_created[path]).sum();
    let never_only_logical = {
        let mut deleted = BTreeSet::new();
        for event in events {
            for page in &event.superseded {
                deleted.insert(page.path.clone());
            }
        }
        deleted.len() as u64
    };
    json!({
        "never_collect": {
            "retired_pages": 0,
            "max_retained_pages": never_pages,
            "retained_pages_teardown": never_pages,
            "retained_bytes_teardown": never_bytes,
            "freed_while_stalled": 0
        },
        "oldest_reader": {
            "physical_readers": reader_spans.len(),
            "max_deferred_pages": oldest_peak_deferred,
            "max_deferred_bytes": oldest_peak_deferred_bytes,
            "freed_while_stalled": freed_while_stalled,
            "freed_after_release": freed_after_release,
            "retained_pages_teardown": oldest_retained.len() as u64,
            "retained_bytes_teardown": oldest_bytes,
            "logical_cursor_only_pages_retired": never_only_logical,
            "logical_cursor_alone_blocks_retirement": false
        },
        "all_created_pages": all_created.len() as u64,
        "all_created_bytes": all_created.values().sum::<u64>(),
        "superseded_entries": superseded_count,
        "superseded_bytes": superseded_bytes,
        "current_reachable_pages": current.len() as u64,
        "current_reachable_bytes": current.iter().map(|p| all_created[p]).sum::<u64>()
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum Scheme {
    Reverse,
    Frontier,
}

#[derive(Clone, Debug, Default, Serialize)]
struct LedgerWork {
    issued: usize,
    release_attempts: usize,
    released: usize,
    index_probes: usize,
    index_writes: usize,
    frontier_writes: usize,
    peak_entries: usize,
}

#[derive(Clone, Debug)]
enum Index {
    Reverse { live: BTreeSet<u64> },
    Frontier { through: u64, gaps: BTreeSet<u64> },
}

pub struct RenewalLedger {
    issued: u64,
    state: Index,
}

impl RenewalLedger {
    pub fn new(scheme: Scheme) -> Self {
        let state = match scheme {
            Scheme::Reverse => Index::Reverse {
                live: BTreeSet::new(),
            },
            Scheme::Frontier => Index::Frontier {
                through: 0,
                gaps: BTreeSet::new(),
            },
        };
        Self { issued: 0, state }
    }

    fn issue(&mut self, work: &mut LedgerWork) -> u64 {
        self.issued += 1;
        work.issued += 1;
        if let Index::Reverse { live } = &mut self.state {
            work.index_probes += 1;
            assert!(live.insert(self.issued));
            work.index_writes += 1;
            work.peak_entries = work.peak_entries.max(live.len());
        }
        self.issued
    }

    fn valid(&self, n: u64) -> bool {
        if n == 0 || n > self.issued {
            return false;
        }
        match &self.state {
            Index::Reverse { live } => live.contains(&n),
            Index::Frontier { through, gaps } => n > *through && !gaps.contains(&n),
        }
    }

    fn release(&mut self, n: u64, work: &mut LedgerWork) -> bool {
        work.release_attempts += 1;
        if n == 0 || n > self.issued {
            return false;
        }
        match &mut self.state {
            Index::Reverse { live } => {
                work.index_probes += 1;
                if !live.remove(&n) {
                    return false;
                }
                work.index_writes += 1;
                work.peak_entries = work.peak_entries.max(live.len());
            }
            Index::Frontier { through, gaps } => {
                if n <= *through {
                    return false;
                }
                if n != *through + 1 {
                    work.index_probes += 1;
                    if !gaps.insert(n) {
                        return false;
                    }
                    work.index_writes += 1;
                    work.peak_entries = work.peak_entries.max(gaps.len());
                } else {
                    *through = n;
                    while *through < self.issued {
                        work.index_probes += 1;
                        if !gaps.remove(&(*through + 1)) {
                            break;
                        }
                        work.index_writes += 1;
                        *through += 1;
                    }
                    work.frontier_writes += 1;
                    work.peak_entries = work.peak_entries.max(gaps.len());
                }
            }
        }
        work.released += 1;
        true
    }

    fn drained(&self) -> bool {
        match &self.state {
            Index::Reverse { live } => live.is_empty(),
            Index::Frontier { through, .. } => *through == self.issued,
        }
    }
}

fn next_permutation(items: &mut [u64]) -> bool {
    let mut i = items.len().saturating_sub(1);
    while i > 0 && items[i - 1] >= items[i] {
        i -= 1;
    }
    if i == 0 {
        return false;
    }
    let mut j = items.len() - 1;
    while items[j] <= items[i - 1] {
        j -= 1;
    }
    items.swap(i - 1, j);
    items[i..].reverse();
    true
}

fn run_renewal_order(scheme: Scheme, order: [u64; 4]) -> LedgerWork {
    let mut ledger = RenewalLedger::new(scheme);
    let mut work = LedgerWork::default();
    let mut issued = Vec::new();
    for _ in 0..4 {
        issued.push(ledger.issue(&mut work));
        let _ = ledger.valid(*issued.last().expect("issued"));
    }
    for n in order {
        assert!(ledger.release(n, &mut work));
        assert!(!ledger.release(n, &mut work));
    }
    assert!(ledger.drained());
    assert_eq!(work.release_attempts, 8);
    assert_eq!(work.released, 4);
    work
}

pub fn renewal_003_control() -> Value {
    let reverse = run_renewal_order(Scheme::Reverse, [1, 2, 3, 4]);
    assert_eq!(reverse.index_probes, 12);
    assert_eq!(reverse.index_writes, 8);
    assert_eq!(reverse.peak_entries, 4);
    let mut frontier = LedgerWork::default();
    let mut min_frontier_probes = usize::MAX;
    let mut max_frontier_probes = 0usize;
    let mut max_frontier_entries = 0usize;
    let mut orders = 0;
    let mut order = [1u64, 2, 3, 4];
    loop {
        orders += 1;
        let work = run_renewal_order(Scheme::Frontier, order);
        min_frontier_probes = min_frontier_probes.min(work.index_probes);
        max_frontier_probes = max_frontier_probes.max(work.index_probes);
        max_frontier_entries = max_frontier_entries.max(work.peak_entries);
        if order == [1, 2, 3, 4] {
            frontier = work;
        }
        if !next_permutation(&mut order) {
            break;
        }
    }
    assert_eq!(orders, 24);
    let mut stalled = BTreeMap::new();
    for scheme in [Scheme::Reverse, Scheme::Frontier] {
        let mut ledger = RenewalLedger::new(scheme);
        let mut work = LedgerWork::default();
        let oldest = ledger.issue(&mut work);
        for _ in 0..2 {
            let transient = ledger.issue(&mut work);
            assert!(ledger.release(transient, &mut work));
        }
        let before_probes = work.index_probes;
        let before_writes = work.index_writes + work.frontier_writes;
        assert!(ledger.release(oldest, &mut work));
        let cleanup_probes = work.index_probes - before_probes;
        let cleanup_writes = work.index_writes + work.frontier_writes - before_writes;
        assert!(ledger.drained());
        stalled.insert(
            scheme,
            json!({
                "cleanup_probes": cleanup_probes,
                "cleanup_writes": cleanup_writes,
                "all_released": true
            }),
        );
    }
    json!({
        "control_kind": "renewal-003-keyed-live-borrow-index",
        "orders": orders,
        "reverse": reverse,
        "frontier_order_1234": frontier,
        "frontier_probe_range": [min_frontier_probes, max_frontier_probes],
        "frontier_peak_entries": max_frontier_entries,
        "duplicate_release_idempotent": true,
        "stalled_first_borrow": stalled,
        "decision": "keep-keyed-live-borrows-as-control"
    })
}
