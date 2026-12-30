//! Immutable version snapshots, navigation/selector reads and a separate oracle.

use super::page::{
    Access, BODY_SECTORS, Decoded, MAX_NAV_PAGES, NAV_CAPACITY, NavEntry, PAGE_BYTES, PageError,
    PageKey, PageKind, PageStore, SELECTOR_CAPACITY, SelectorEntry,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Put,
    Delete,
    Restore,
    LateCorrect,
}

impl Operation {
    pub fn code(self) -> u8 {
        match self {
            Self::Put => 0,
            Self::Delete => 1,
            Self::Restore => 2,
            Self::LateCorrect => 3,
        }
    }

    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Put),
            1 => Some(Self::Delete),
            2 => Some(Self::Restore),
            3 => Some(Self::LateCorrect),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub id: u32,
    pub recorded: u64,
    pub effective: i64,
    pub deleted: bool,
    pub operation: Operation,
    pub predecessor: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    Latest { pin: u64 },
    Effective { bound: i64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Selected {
        version_id: u32,
        recorded: u64,
        effective: i64,
        deleted: bool,
        selector_page: u32,
    },
    Absent,
    Failure {
        kind: PageKind,
        error: PageError,
    },
    Revoked,
    TooDeep {
        total_pages: u32,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reads {
    pub nav_pages: u32,
    pub selector_pages: u32,
    pub body_sectors: u64,
}

impl Reads {
    pub fn sectors(self) -> u64 {
        u64::from(self.nav_pages) + u64::from(self.selector_pages) + self.body_sectors
    }

    pub fn bytes(self) -> u64 {
        self.sectors() * PAGE_BYTES as u64
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LookupResult {
    pub outcome: Outcome,
    pub reads: Reads,
}

#[derive(Clone, Copy, Debug)]
pub struct ReadContext {
    pub access: Access,
    pub revoked: bool,
    pub allow_body: bool,
}

impl ReadContext {
    pub fn normal() -> Self {
        Self {
            access: Access::Present,
            revoked: false,
            allow_body: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SnapshotPages {
    pub generation: u64,
    pub key: u32,
    pub versions: Vec<Version>,
    pub trusted_count: u64,
    pub nav_pages: u32,
    pub selector_pages: u32,
}

impl SnapshotPages {
    pub fn build(versions: &[Version], generation: u64, key: u32) -> Self {
        let mut ordered = versions.to_vec();
        ordered.sort_by_key(|version| version.recorded);
        for pair in ordered.windows(2) {
            assert!(pair[0].recorded < pair[1].recorded, "recorded order");
        }
        let count = |capacity| {
            u32::try_from(ordered.len().div_ceil(capacity).max(1)).expect("fixture page count")
        };
        let nav_pages = count(NAV_CAPACITY);
        let selector_pages = count(SELECTOR_CAPACITY);
        let trusted_count = ordered.len() as u64;
        Self {
            generation,
            key,
            versions: ordered,
            trusted_count,
            nav_pages,
            selector_pages,
        }
    }

    pub fn nav_key(&self, index: u32) -> PageKey {
        PageKey {
            kind: PageKind::Nav,
            generation: self.generation,
            key: self.key,
            index,
        }
    }

    pub fn selector_key(&self, index: u32) -> PageKey {
        PageKey {
            kind: PageKind::Selector,
            generation: self.generation,
            key: self.key,
            index,
        }
    }

    pub fn install(&self, store: &mut PageStore) {
        for page in 0..self.nav_pages {
            let start = page as usize * NAV_CAPACITY;
            let end = (start + NAV_CAPACITY).min(self.versions.len());
            let entries: Vec<NavEntry> = self.versions[start..end]
                .iter()
                .map(|version| NavEntry {
                    recorded: version.recorded,
                    effective: version.effective,
                })
                .collect();
            store.write_nav(self.nav_key(page), self.nav_pages, &entries);
        }
        for page in 0..self.selector_pages {
            let start = page as usize * SELECTOR_CAPACITY;
            let end = (start + SELECTOR_CAPACITY).min(self.versions.len());
            let entries: Vec<SelectorEntry> = self.versions[start..end]
                .iter()
                .map(|version| SelectorEntry {
                    recorded: version.recorded,
                    effective: version.effective,
                    version_id: version.id,
                    body_sector: u32::try_from(u64::from(version.id) * BODY_SECTORS)
                        .expect("fixture address"),
                    deleted: version.deleted,
                    operation: version.operation.code(),
                    predecessor: version.predecessor,
                })
                .collect();
            store.write_selector(self.selector_key(page), self.selector_pages, &entries);
        }
    }
}

fn fail(kind: PageKind, error: PageError, reads: Reads) -> LookupResult {
    LookupResult {
        outcome: Outcome::Failure { kind, error },
        reads,
    }
}

pub(super) fn expected_nav_count(pages: &SnapshotPages, index: u32) -> usize {
    let start = index as u64 * NAV_CAPACITY as u64;
    let remaining = pages.trusted_count.saturating_sub(start);
    remaining.min(NAV_CAPACITY as u64) as usize
}

pub(super) fn expected_selector_count(pages: &SnapshotPages, index: u32) -> usize {
    let start = index as u64 * SELECTOR_CAPACITY as u64;
    let remaining = pages.trusted_count.saturating_sub(start);
    remaining.min(SELECTOR_CAPACITY as u64) as usize
}

fn select_nav(query: Query, entries: &[(usize, NavEntry)]) -> Option<(usize, NavEntry)> {
    match query {
        Query::Latest { pin } => entries
            .iter()
            .filter(|(_, entry)| entry.recorded <= pin)
            .max_by_key(|(rank, entry)| (*rank, entry.recorded))
            .map(|(rank, entry)| (*rank, *entry)),
        Query::Effective { bound } => entries
            .iter()
            .filter(|(_, entry)| entry.effective <= bound)
            .max_by_key(|(rank, entry)| (entry.effective, entry.recorded, *rank))
            .map(|(rank, entry)| (*rank, *entry)),
    }
}

/// Navigation scan bounded by MAX_NAV_PAGES. The selector page is chosen
/// by the winner's ordinal rank; no oracle or resident map is consulted.
pub fn lookup(
    pages: &SnapshotPages,
    store: &PageStore,
    query: Query,
    context: ReadContext,
) -> LookupResult {
    let mut reads = Reads::default();
    if context.revoked {
        return LookupResult {
            outcome: Outcome::Revoked,
            reads,
        };
    }
    if context.access == Access::Denied {
        reads.nav_pages = 1;
        return fail(PageKind::Nav, PageError::Denied, reads);
    }
    let first_key = pages.nav_key(0);
    reads.nav_pages = 1;
    let decoded = match store.read(first_key, context.access) {
        Ok(Decoded::Nav(entries)) => entries,
        Ok(Decoded::Selector(_)) => return fail(PageKind::Nav, PageError::Corrupted, reads),
        Err(error) => return fail(PageKind::Nav, error, reads),
    };
    if decoded.len() != expected_nav_count(pages, 0) {
        return fail(PageKind::Nav, PageError::Incomplete, reads);
    }
    let total = match store.nav_total(first_key) {
        Some(total) => total,
        None => return fail(PageKind::Nav, PageError::Corrupted, reads),
    };
    if total != pages.nav_pages {
        return fail(PageKind::Nav, PageError::Stale, reads);
    }
    if total > MAX_NAV_PAGES {
        return LookupResult {
            outcome: Outcome::TooDeep { total_pages: total },
            reads,
        };
    }
    let mut all: Vec<(usize, NavEntry)> = decoded.into_iter().enumerate().collect();
    let mut last_recorded = all.last().map(|(_, entry)| entry.recorded);
    let mut next_page = 1u32;
    // Recorded pins stop after the page containing the pin. Effective
    // bounds inspect every bounded page because signed times are unordered.
    while next_page < total {
        let stop = match (query, last_recorded) {
            (Query::Latest { pin }, Some(last)) if last >= pin => true,
            (Query::Latest { pin: 0 }, None) => true,
            _ => false,
        };
        if stop {
            break;
        }
        let key = pages.nav_key(next_page);
        reads.nav_pages += 1;
        let entries = match store.read(key, context.access) {
            Ok(Decoded::Nav(entries)) => entries,
            Ok(Decoded::Selector(_)) => {
                return fail(PageKind::Nav, PageError::Corrupted, reads);
            }
            Err(error) => return fail(PageKind::Nav, error, reads),
        };
        if store.nav_total(key) != Some(total) {
            return fail(PageKind::Nav, PageError::Stale, reads);
        }
        if entries.len() != expected_nav_count(pages, next_page) {
            return fail(PageKind::Nav, PageError::Incomplete, reads);
        }
        let base = all.len();
        for (i, entry) in entries.into_iter().enumerate() {
            all.push((base + i, entry));
        }
        last_recorded = all.last().map(|(_, entry)| entry.recorded);
        next_page += 1;
    }
    let Some((rank, winner)) = select_nav(query, &all) else {
        return LookupResult {
            outcome: Outcome::Absent,
            reads,
        };
    };
    let selector_page = (rank / SELECTOR_CAPACITY) as u32;
    let offset = rank % SELECTOR_CAPACITY;
    let selector_key = pages.selector_key(selector_page);
    reads.selector_pages = 1;
    let selected = match store.read(selector_key, context.access) {
        Ok(Decoded::Selector(entries)) => entries,
        Ok(Decoded::Nav(_)) => {
            return fail(PageKind::Selector, PageError::Corrupted, reads);
        }
        Err(error) => return fail(PageKind::Selector, error, reads),
    };
    if selected.len() != expected_selector_count(pages, selector_page) {
        return fail(PageKind::Selector, PageError::Incomplete, reads);
    }
    let Some(entry) = selected.get(offset).copied() else {
        return fail(PageKind::Selector, PageError::Corrupted, reads);
    };
    if entry.recorded != winner.recorded || entry.effective != winner.effective {
        return fail(PageKind::Selector, PageError::Stale, reads);
    }
    if context.allow_body && !entry.deleted {
        reads.body_sectors += BODY_SECTORS;
    }
    LookupResult {
        outcome: Outcome::Selected {
            version_id: entry.version_id,
            recorded: entry.recorded,
            effective: entry.effective,
            deleted: entry.deleted,
            selector_page,
        },
        reads,
    }
}

/// Independent full scan used only to check results in tests.
pub fn oracle_latest(versions: &[Version], pin: u64) -> Option<&Version> {
    versions
        .iter()
        .filter(|version| version.recorded <= pin)
        .max_by_key(|version| (version.recorded, version.id))
}

pub fn oracle_effective(versions: &[Version], bound: i64) -> Option<&Version> {
    versions
        .iter()
        .filter(|version| version.effective <= bound)
        .max_by_key(|version| (version.effective, version.recorded, version.id))
}

pub fn oracle_skipping_deleted(versions: &[Version], pin: u64) -> Option<&Version> {
    versions
        .iter()
        .filter(|version| !version.deleted && version.recorded <= pin)
        .max_by_key(|version| (version.recorded, version.id))
}
