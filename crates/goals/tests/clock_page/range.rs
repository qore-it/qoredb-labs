//! Bounded recorded-range reads through navigation and selector pages.

use super::history::{
    Operation, ReadContext, Reads, SnapshotPages, Version, expected_nav_count,
    expected_selector_count,
};
use super::page::{Decoded, MAX_NAV_PAGES, PageError, PageKind, PageStore, SELECTOR_CAPACITY};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RangeResult {
    Done {
        versions: Vec<Version>,
        reads: Reads,
    },
    Empty {
        reads: Reads,
    },
    Failure {
        kind: PageKind,
        error: PageError,
        reads: Reads,
    },
    Refused {
        needed: u32,
        limit: u32,
        reads: Reads,
    },
}

pub fn range_at_pin(
    pages: &SnapshotPages,
    store: &PageStore,
    from: u64,
    to: u64,
    max_selector_pages: u32,
    context: ReadContext,
) -> RangeResult {
    let mut reads = Reads::default();
    if context.revoked {
        return RangeResult::Failure {
            kind: PageKind::Nav,
            error: PageError::Denied,
            reads,
        };
    }
    if pages.nav_pages > MAX_NAV_PAGES {
        reads.nav_pages = 1;
        return RangeResult::Refused {
            needed: pages.nav_pages,
            limit: MAX_NAV_PAGES,
            reads,
        };
    }
    let mut matching: Vec<usize> = Vec::new();
    let mut clocks = Vec::new();
    for page in 0..pages.nav_pages {
        let key = pages.nav_key(page);
        reads.nav_pages += 1;
        let entries = match store.read(key, context.access) {
            Ok(Decoded::Nav(entries)) => entries,
            Ok(Decoded::Selector(_)) => {
                return RangeResult::Failure {
                    kind: PageKind::Nav,
                    error: PageError::Corrupted,
                    reads,
                };
            }
            Err(error) => {
                return RangeResult::Failure {
                    kind: PageKind::Nav,
                    error,
                    reads,
                };
            }
        };
        if store.nav_total(key) != Some(pages.nav_pages) {
            return RangeResult::Failure {
                kind: PageKind::Nav,
                error: PageError::Stale,
                reads,
            };
        }
        if entries.len() != expected_nav_count(pages, page) {
            return RangeResult::Failure {
                kind: PageKind::Nav,
                error: PageError::Incomplete,
                reads,
            };
        }
        for entry in entries {
            if entry.recorded >= from && entry.recorded <= to {
                matching.push(clocks.len());
            }
            clocks.push((entry.recorded, entry.effective));
        }
    }
    if matching.is_empty() {
        return RangeResult::Empty { reads };
    }
    let mut selector_pages: Vec<u32> = matching
        .iter()
        .map(|rank| (rank / SELECTOR_CAPACITY) as u32)
        .collect();
    selector_pages.sort_unstable();
    selector_pages.dedup();
    if selector_pages.len() as u32 > max_selector_pages {
        return RangeResult::Refused {
            needed: selector_pages.len() as u32,
            limit: max_selector_pages,
            reads,
        };
    }
    let mut versions = Vec::new();
    for page in selector_pages {
        let key = pages.selector_key(page);
        reads.selector_pages += 1;
        let entries = match store.read(key, context.access) {
            Ok(Decoded::Selector(entries)) => entries,
            Ok(Decoded::Nav(_)) => {
                return RangeResult::Failure {
                    kind: PageKind::Selector,
                    error: PageError::Corrupted,
                    reads,
                };
            }
            Err(error) => {
                return RangeResult::Failure {
                    kind: PageKind::Selector,
                    error,
                    reads,
                };
            }
        };
        if entries.len() != expected_selector_count(pages, page) {
            return RangeResult::Failure {
                kind: PageKind::Selector,
                error: PageError::Incomplete,
                reads,
            };
        }
        for (i, entry) in entries.into_iter().enumerate() {
            if clocks[page as usize * SELECTOR_CAPACITY + i] != (entry.recorded, entry.effective) {
                return RangeResult::Failure {
                    kind: PageKind::Selector,
                    error: PageError::Stale,
                    reads,
                };
            }
            if entry.recorded >= from && entry.recorded <= to {
                let Some(operation) = Operation::from_code(entry.operation) else {
                    return RangeResult::Failure {
                        kind: PageKind::Selector,
                        error: PageError::Corrupted,
                        reads,
                    };
                };
                versions.push(Version {
                    id: entry.version_id,
                    recorded: entry.recorded,
                    effective: entry.effective,
                    deleted: entry.deleted,
                    operation,
                    predecessor: entry.predecessor,
                });
            }
        }
    }
    versions.sort_by_key(|version| version.recorded);
    RangeResult::Done { versions, reads }
}
