//! Scan, paid resident clocks and D054-inspired logical cut controls.

use super::history::{
    Operation, Outcome, Query, ReadContext, SnapshotPages, Version, lookup, oracle_effective,
    oracle_latest,
};
use super::page::{
    Access, BODY_SECTORS, Decoded, PAGE_BYTES, PageError, PageKind, PageStore, SELECTOR_CAPACITY,
    SelectorEntry,
};

pub const CUT_DEPTHS: [u64; 2] = [24, 384];
pub const CLOCK_ENTRY_BYTES: u64 = 16;
pub const VOLUME_HEADER_BYTES: u64 = 32;
pub const RESIDENT_ENTRY_BYTES: u64 = 16;

fn fixture(depth: u64) -> Vec<Version> {
    (0..depth)
        .map(|i| {
            let recorded = 50 + i * 97;
            let effective = if i + 1 == depth {
                -9
            } else {
                ((i * 11) % 17) as i64 - 8
            };
            let (deleted, operation) = match i % 9 {
                4 => (true, Operation::Delete),
                7 => (false, Operation::Restore),
                _ if i + 1 == depth => (false, Operation::LateCorrect),
                _ => (false, Operation::Put),
            };
            Version {
                id: i as u32,
                recorded,
                effective,
                deleted,
                operation,
                predecessor: i.checked_sub(1).map(|v| v as u32),
            }
        })
        .collect()
}

fn queries(versions: &[Version]) -> Vec<Query> {
    let mut pins: Vec<u64> = vec![0, versions.last().map(|v| v.recorded + 100).unwrap_or(0)];
    let mut bounds: Vec<i64> = Vec::new();
    for version in versions {
        pins.push(version.recorded - 1);
        pins.push(version.recorded);
        pins.push(version.recorded + 1);
        bounds.push(version.effective - 1);
        bounds.push(version.effective);
        bounds.push(version.effective + 1);
    }
    pins.sort_unstable();
    pins.dedup();
    bounds.sort_unstable();
    bounds.dedup();
    let mut out: Vec<Query> = pins.into_iter().map(|pin| Query::Latest { pin }).collect();
    out.extend(bounds.into_iter().map(|bound| Query::Effective { bound }));
    out
}

fn expected_outcome(versions: &[Version], query: Query) -> Outcome {
    let winner = match query {
        Query::Latest { pin } => oracle_latest(versions, pin),
        Query::Effective { bound } => oracle_effective(versions, bound),
    };
    let Some(winner) = winner else {
        return Outcome::Absent;
    };
    let rank = versions
        .iter()
        .position(|version| version.id == winner.id)
        .expect("winner rank");
    Outcome::Selected {
        version_id: winner.id,
        recorded: winner.recorded,
        effective: winner.effective,
        deleted: winner.deleted,
        selector_page: (rank / SELECTOR_CAPACITY) as u32,
    }
}

fn read_selector(
    pages: &SnapshotPages,
    store: &PageStore,
    rank: usize,
    allow_body: bool,
    sectors: &mut u64,
) -> (Option<SelectorEntry>, u32) {
    let page = (rank / SELECTOR_CAPACITY) as u32;
    let offset = rank % SELECTOR_CAPACITY;
    *sectors += 1;
    let Ok(Decoded::Selector(entries)) = store.read(pages.selector_key(page), Access::Present)
    else {
        return (None, page);
    };
    let entry = entries.get(offset).copied();
    if let Some(entry) = entry
        && allow_body
        && !entry.deleted
    {
        *sectors += BODY_SECTORS;
    }
    (entry, page)
}

fn outcome_from_entry(entry: Option<SelectorEntry>, page: u32) -> Outcome {
    match entry {
        Some(entry) => Outcome::Selected {
            version_id: entry.version_id,
            recorded: entry.recorded,
            effective: entry.effective,
            deleted: entry.deleted,
            selector_page: page,
        },
        None => Outcome::Failure {
            kind: PageKind::Selector,
            error: PageError::Corrupted,
        },
    }
}

fn scan_lookup(
    pages: &SnapshotPages,
    store: &PageStore,
    query: Query,
    sectors: &mut u64,
) -> Outcome {
    let mut all: Vec<SelectorEntry> = Vec::new();
    for page in 0..pages.selector_pages {
        *sectors += 1;
        match store.read(pages.selector_key(page), Access::Present) {
            Ok(Decoded::Selector(entries)) => all.extend(entries),
            _ => {
                return Outcome::Failure {
                    kind: PageKind::Selector,
                    error: PageError::Corrupted,
                };
            }
        }
    }
    let selected = all
        .iter()
        .copied()
        .enumerate()
        .max_by_key(|(rank, entry)| match query {
            Query::Latest { pin } => {
                (entry.recorded <= pin).then_some((i128::from(entry.recorded), 0i128, *rank))
            }
            Query::Effective { bound } => (entry.effective <= bound).then_some((
                i128::from(entry.effective),
                i128::from(entry.recorded),
                *rank,
            )),
        });
    match selected.and_then(|(rank, entry)| {
        (match query {
            Query::Latest { pin } => entry.recorded <= pin,
            Query::Effective { bound } => entry.effective <= bound,
        })
        .then_some((rank, entry))
    }) {
        Some((rank, entry)) => {
            let page = (rank / SELECTOR_CAPACITY) as u32;
            if !entry.deleted {
                *sectors += BODY_SECTORS;
            }
            outcome_from_entry(Some(entry), page)
        }
        None => Outcome::Absent,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Winner {
    rank: usize,
    recorded: u64,
    effective: i64,
}

#[derive(Clone)]
struct ClockVector {
    first_rank: usize,
    entries: Vec<(u64, i64)>,
    exact_bytes: u64,
    sectors: u64,
}

impl ClockVector {
    fn volume(versions: &[Version], first_rank: usize) -> Self {
        let entries: Vec<_> = versions
            .iter()
            .map(|version| (version.recorded, version.effective))
            .collect();
        let exact_bytes = VOLUME_HEADER_BYTES + entries.len() as u64 * CLOCK_ENTRY_BYTES;
        let sectors = exact_bytes.div_ceil(PAGE_BYTES as u64);
        Self {
            first_rank,
            entries,
            exact_bytes,
            sectors,
        }
    }

    fn best(&self, query: Query) -> Option<Winner> {
        let mut best: Option<((i128, i128), Winner)> = None;
        for (offset, (recorded, effective)) in self.entries.iter().enumerate() {
            let key = match query {
                Query::Latest { pin } => {
                    if *recorded > pin {
                        continue;
                    }
                    (i128::from(*recorded), 0i128)
                }
                Query::Effective { bound } => {
                    if *effective > bound {
                        continue;
                    }
                    (i128::from(*effective), i128::from(*recorded))
                }
            };
            let candidate = Winner {
                rank: self.first_rank + offset,
                recorded: *recorded,
                effective: *effective,
            };
            if best.is_none_or(|(old_key, old)| {
                key > old_key || (key == old_key && candidate.rank > old.rank)
            }) {
                best = Some((key, candidate));
            }
        }
        best.map(|(_, winner)| winner)
    }
}

#[derive(Clone)]
struct ResidentVector {
    clocks: ClockVector,
}

impl ResidentVector {
    fn build(versions: &[Version]) -> Self {
        let entries: Vec<_> = versions
            .iter()
            .map(|version| (version.recorded, version.effective))
            .collect();
        Self {
            clocks: ClockVector {
                first_rank: 0,
                exact_bytes: entries.len() as u64 * RESIDENT_ENTRY_BYTES,
                entries,
                sectors: 0,
            },
        }
    }
    fn best(&self, query: Query) -> Option<Winner> {
        self.clocks.best(query)
    }
    fn bytes(&self) -> u64 {
        self.clocks.exact_bytes
    }
}

struct CutModel {
    older: ClockVector,
    current: ClockVector,
}

fn resident_lookup(
    pages: &SnapshotPages,
    store: &PageStore,
    resident: &ResidentVector,
    query: Query,
    sectors: &mut u64,
) -> Outcome {
    let Some(winner) = resident.best(query) else {
        return Outcome::Absent;
    };
    let (entry, page) = read_selector(pages, store, winner.rank, true, sectors);
    outcome_from_entry(entry, page)
}

fn merge_cut(query: Query, current: Option<Winner>, older: Option<Winner>) -> Option<Winner> {
    match (current, older) {
        (Some(cur), Some(old)) => {
            if matches!(query, Query::Latest { .. })
                || (cur.effective, cur.recorded) >= (old.effective, old.recorded)
            {
                Some(cur)
            } else {
                Some(old)
            }
        }
        (Some(cur), None) => Some(cur),
        (None, Some(old)) => Some(old),
        (None, None) => None,
    }
}

fn cut_lookup(
    pages: &SnapshotPages,
    store: &PageStore,
    model: &CutModel,
    query: Query,
    complete: bool,
    sectors: &mut u64,
) -> Outcome {
    let current_best = model.current.best(query);
    let found;
    if complete {
        *sectors += model.current.sectors + model.older.sectors;
        let older_best = model.older.best(query);
        found = merge_cut(query, current_best, older_best);
    } else {
        *sectors += model.current.sectors;
        let stop = match (query, current_best) {
            (Query::Latest { .. }, Some(_)) => true,
            (Query::Effective { bound }, Some(winner)) => winner.effective == bound,
            _ => false,
        };
        if stop {
            found = current_best;
        } else {
            *sectors += model.older.sectors;
            let older_best = model.older.best(query);
            found = merge_cut(query, current_best, older_best);
        }
    }
    let Some(winner) = found else {
        return Outcome::Absent;
    };
    let (entry, page) = read_selector(pages, store, winner.rank, true, sectors);
    outcome_from_entry(entry, page)
}

#[derive(Clone, Debug, Default)]
pub struct CutRow {
    pub depth: u64,
    pub split_recorded: u64,
    pub queries: u64,
    pub live_answers: u64,
    pub deleted_answers: u64,
    pub absent_answers: u64,
    pub scan_total_sectors: u64,
    pub scan_max_sectors: u64,
    pub resident_total_sectors: u64,
    pub resident_max_sectors: u64,
    pub resident_bytes_per_key: u64,
    pub adaptive_total_sectors: u64,
    pub adaptive_max_sectors: u64,
    pub complete_cut_total_sectors: u64,
    pub complete_cut_max_sectors: u64,
    pub partial_cut_total_sectors: u64,
    pub partial_cut_max_sectors: u64,
    pub volume_exact_bytes: u64,
    pub volume_sector_bytes: u64,
    pub volume_sectors: u64,
    pub sector_agreement: bool,
}

pub fn compare(depth: u64) -> CutRow {
    let versions = fixture(depth);
    let pages = SnapshotPages::build(&versions, 7, 1);
    let mut store = PageStore::new();
    pages.install(&mut store);
    let split = versions.len() / 2 + 1;
    let split_recorded = versions[split - 1].recorded;
    let older = ClockVector::volume(&pages.versions[..split], 0);
    let current = ClockVector::volume(&pages.versions[split..], split);
    let model = CutModel { older, current };
    let resident = ResidentVector::build(&pages.versions);
    let mut row = CutRow {
        depth,
        split_recorded,
        resident_bytes_per_key: resident.bytes(),
        volume_exact_bytes: model.older.exact_bytes + model.current.exact_bytes,
        volume_sectors: model.older.sectors + model.current.sectors,
        volume_sector_bytes: (model.older.sectors + model.current.sectors) * PAGE_BYTES as u64,
        sector_agreement: true,
        ..CutRow::default()
    };
    for query in queries(&versions) {
        row.queries += 1;
        let expected = expected_outcome(&pages.versions, query);
        let mut scan = 0u64;
        let mut resident_sectors = 0u64;
        let mut complete = 0u64;
        let mut partial = 0u64;
        let scan_out = scan_lookup(&pages, &store, query, &mut scan);
        let resident_out = resident_lookup(&pages, &store, &resident, query, &mut resident_sectors);
        let adaptive = lookup(&pages, &store, query, ReadContext::normal());
        let complete_out = cut_lookup(&pages, &store, &model, query, true, &mut complete);
        let partial_out = cut_lookup(&pages, &store, &model, query, false, &mut partial);
        for out in [
            &scan_out,
            &resident_out,
            &adaptive.outcome,
            &complete_out,
            &partial_out,
        ] {
            assert_eq!(out, &expected, "cut/scan mismatch {query:?}");
        }
        row.sector_agreement &= scan_out == resident_out
            && resident_out == adaptive.outcome
            && adaptive.outcome == complete_out
            && complete_out == partial_out;
        let adaptive_sectors = adaptive.reads.sectors();
        row.scan_total_sectors += scan;
        row.resident_total_sectors += resident_sectors;
        row.adaptive_total_sectors += adaptive_sectors;
        row.complete_cut_total_sectors += complete;
        row.partial_cut_total_sectors += partial;
        row.scan_max_sectors = row.scan_max_sectors.max(scan);
        row.resident_max_sectors = row.resident_max_sectors.max(resident_sectors);
        row.adaptive_max_sectors = row.adaptive_max_sectors.max(adaptive_sectors);
        row.complete_cut_max_sectors = row.complete_cut_max_sectors.max(complete);
        row.partial_cut_max_sectors = row.partial_cut_max_sectors.max(partial);
        match expected {
            Outcome::Selected { deleted: true, .. } => row.deleted_answers += 1,
            Outcome::Selected { deleted: false, .. } => row.live_answers += 1,
            Outcome::Absent => row.absent_answers += 1,
            _ => unreachable!(),
        }
    }
    row
}

pub fn rows() -> Vec<CutRow> {
    CUT_DEPTHS.iter().map(|&depth| compare(depth)).collect()
}

pub fn validate() -> CutStats {
    let rows = rows();
    assert_eq!(rows.len(), 2);
    for row in &rows {
        assert!(row.sector_agreement);
        assert!(row.queries > 0);
        assert!(row.adaptive_total_sectors >= row.resident_total_sectors);
        assert!(row.partial_cut_total_sectors <= row.complete_cut_total_sectors);
        assert!(row.scan_total_sectors >= row.resident_total_sectors);
        assert!(row.volume_exact_bytes > 0);
        assert!(row.volume_sector_bytes >= row.volume_exact_bytes);
    }
    let r24 = &rows[0];
    assert_eq!(r24.depth, 24);
    assert_eq!(r24.resident_bytes_per_key, 384);
    assert_eq!(r24.volume_exact_bytes, 448);
    assert_eq!(r24.volume_sectors, 2);
    let r384 = &rows[1];
    assert_eq!(r384.depth, 384);
    assert_eq!(r384.resident_bytes_per_key, 6144);
    assert_eq!(r384.volume_exact_bytes, 6208);
    assert_eq!(r384.volume_sectors, 14);
    assert!(r384.adaptive_max_sectors >= 13);
    CutStats {
        rows: rows.len() as u64,
        total_queries: rows.iter().map(|row| row.queries).sum(),
        agreement: rows.iter().all(|row| row.sector_agreement),
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CutStats {
    pub rows: u64,
    pub total_queries: u64,
    pub agreement: bool,
}
