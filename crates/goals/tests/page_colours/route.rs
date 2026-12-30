//! Immutable version semantics, a sorted route index and page reads.

use std::collections::BTreeMap;

pub(super) const CLOCK_BITS: u64 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Operation {
    Put,
    Delete,
    Restore,
    LateCorrect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Version {
    pub id: usize,
    pub effective: u32,
    pub deleted: bool,
    pub predecessor: Option<usize>,
    pub operation: Operation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Query {
    Recorded,
    Effective(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PageAccess {
    Present,
    Missing,
    Denied,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PageRead {
    Selected { id: usize, deleted: bool },
    Missing,
    Denied,
    NoCandidate,
}

pub(super) struct Page {
    entries: Vec<Version>,
}

pub(super) struct PageStore {
    pages: Vec<Page>,
}

impl PageStore {
    pub(super) fn from_versions(versions: &[Version], capacity: usize) -> Self {
        let mut by_id = BTreeMap::new();
        for version in versions {
            by_id.insert(version.id, version.clone());
        }
        let page_count = by_id.keys().map(|&id| id / capacity + 1).max().unwrap_or(0);
        let mut pages: Vec<Page> = (0..page_count)
            .map(|_| Page {
                entries: Vec::new(),
            })
            .collect();
        for version in by_id.into_values() {
            pages[version.id / capacity].entries.push(version);
        }
        Self { pages }
    }

    pub(super) fn read(
        &self,
        page: usize,
        visible: &[usize],
        query: Query,
        access: PageAccess,
    ) -> PageRead {
        match access {
            PageAccess::Missing => return PageRead::Missing,
            PageAccess::Denied => return PageRead::Denied,
            PageAccess::Present => {}
        }
        let Some(shelf) = self.pages.get(page) else {
            return PageRead::Missing;
        };
        let mut selected: Option<&Version> = None;
        for entry in &shelf.entries {
            if !visible.contains(&entry.id) {
                continue;
            }
            let eligible = match query {
                Query::Recorded => true,
                Query::Effective(bound) => entry.effective <= bound,
            };
            if !eligible {
                continue;
            }
            let better = match selected {
                None => true,
                Some(old) => match query {
                    Query::Recorded => entry.id > old.id,
                    Query::Effective(_) => (entry.effective, entry.id) > (old.effective, old.id),
                },
            };
            if better {
                selected = Some(entry);
            }
        }
        match selected {
            Some(version) => PageRead::Selected {
                id: version.id,
                deleted: version.deleted,
            },
            None => PageRead::NoCandidate,
        }
    }
}

#[derive(Clone, Copy)]
struct Separator {
    effective: u32,
    id: usize,
    page: usize,
}

pub(super) struct RouteIndex {
    effective: Vec<Separator>,
    recorded: Vec<Separator>,
    page_count: usize,
}

impl RouteIndex {
    pub(super) fn build(versions: &[Version], capacity: usize) -> Self {
        let mut effective: Vec<Separator> = versions
            .iter()
            .map(|version| Separator {
                effective: version.effective,
                id: version.id,
                page: version.id / capacity,
            })
            .collect();
        effective.sort_by_key(|entry| (entry.effective, entry.id));
        let mut recorded = effective.clone();
        recorded.sort_by_key(|entry| entry.id);
        let page_count = versions
            .iter()
            .map(|version| version.id / capacity + 1)
            .max()
            .unwrap_or(0);
        Self {
            effective,
            recorded,
            page_count,
        }
    }

    pub(super) fn route(&self, query: Query) -> Option<usize> {
        match query {
            Query::Recorded => self.recorded.last().map(|entry| entry.page),
            Query::Effective(bound) => {
                let end = self
                    .effective
                    .partition_point(|entry| entry.effective <= bound);
                end.checked_sub(1).map(|index| self.effective[index].page)
            }
        }
    }

    pub(super) fn entries(&self) -> usize {
        self.effective.len()
    }

    pub(super) fn metadata_bits(&self) -> u64 {
        let max_page = self.page_count.saturating_sub(1) as u64;
        let page_bits = if max_page == 0 {
            0
        } else {
            u64::from(u64::BITS) - u64::from(max_page.leading_zeros())
        };
        self.effective.len() as u64 * (CLOCK_BITS + page_bits)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LookupOutcome {
    Selected {
        id: usize,
        deleted: bool,
        page: usize,
    },
    Absent,
    Missing,
    Denied,
    Revoked,
    NoCandidate {
        page: usize,
    },
}

pub(super) fn lookup(
    index: &RouteIndex,
    store: &PageStore,
    visible: &[usize],
    query: Query,
    access: PageAccess,
    revoked: bool,
) -> LookupOutcome {
    if revoked {
        return LookupOutcome::Revoked;
    }
    let Some(page) = index.route(query) else {
        return LookupOutcome::Absent;
    };
    match store.read(page, visible, query, access) {
        PageRead::Selected { id, deleted } => LookupOutcome::Selected { id, deleted, page },
        PageRead::Missing => LookupOutcome::Missing,
        PageRead::Denied => LookupOutcome::Denied,
        PageRead::NoCandidate => LookupOutcome::NoCandidate { page },
    }
}
