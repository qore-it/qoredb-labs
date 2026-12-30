//! File-backed store: selector state, staged path-copy updates and retirement.

use super::codec::Ordinal;
use super::format::{Format, Record};
use super::ops::{Staged, create_tree, stage_put, transition_check, verify_candidate};
use super::pages::{remove_page, write_unit};
use super::schema::{DOMAIN, LeaseWork, MAX_PENDING_UNSELECTED_FILES, Pin, Policy, Refusal, Token};
use super::state::{LeaseState, RetireEntry, load_state, save_state};
use super::tree::{LeafEntry, PageKind, PageRef, RootMeta};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub struct StagedUpdate {
    pub old_root: RootMeta,
    pub candidate: RootMeta,
    pub superseded: Vec<PageRef>,
    pub created: Vec<PageRef>,
    pub leaf: LeafEntry,
    pub segment: u128,
    pub append: bool,
    pub records: Vec<Record>,
    pub hot_reads: u64,
    pub hot_writes: u64,
    pub path_pages_written: u64,
}

#[derive(Clone)]
pub struct UpdateOutcome {
    pub candidate: RootMeta,
    pub superseded: Vec<PageRef>,
    pub created: Vec<PageRef>,
    pub leaf: LeafEntry,
    pub segment: u128,
    pub append: bool,
    pub hot_reads: u64,
    pub hot_writes: u64,
    pub path_pages_written: u64,
}

pub struct RetireOutcome {
    pub checks: u64,
    pub deleted: u64,
    pub deferred: u64,
    pub bytes_freed: u64,
    pub remaining: usize,
}

pub struct UnselectedOutcome {
    pub deleted: u64,
    pub deferred: u64,
    pub bytes_freed: u64,
    pub remaining: usize,
}

pub struct Store {
    pub root: PathBuf,
    pub state: LeaseState,
    pub lease_refs: BTreeMap<String, BTreeSet<u64>>,
    pub work: LeaseWork,
}

impl Store {
    pub fn create(
        root: &Path,
        domain: &str,
        format: Format,
        unit_path: &str,
        records: &[Record],
    ) -> Result<(Self, Vec<PageRef>, LeafEntry), Refusal> {
        if domain != DOMAIN {
            return Err(Refusal::WrongDomain);
        }
        if root.join("lease/state.json").try_exists()? {
            return Err(Refusal::StaleSelection);
        }
        let mut work = LeaseWork::default();
        let (meta, entry) = create_tree(root, domain, format, unit_path, records, &mut work)?;
        let created = vec![
            PageRef {
                path: meta.root_path.clone(),
                digest: meta.root_digest,
                bytes: meta.root_bytes,
                kind: PageKind::Node,
            },
            PageRef::unit(&entry),
        ];
        let state = LeaseState {
            root: meta,
            retired: BTreeMap::new(),
            leases: BTreeMap::new(),
            next_lease: 1,
            unselected: BTreeSet::new(),
            policy: Policy::default(),
            pins: Vec::new(),
            cursor: Token {
                domain: domain.to_owned(),
                next_seq: Ordinal::ZERO,
            },
        };
        save_state(root, &state, &mut work)?;
        let store = Self {
            root: root.to_path_buf(),
            state,
            lease_refs: BTreeMap::new(),
            work,
        };
        Ok((store, created, entry))
    }

    pub fn open(root: &Path, expected_domain: &str) -> Result<Self, Refusal> {
        let mut work = LeaseWork::default();
        let state = load_state(root, &mut work, expected_domain)?;
        let lease_refs = rebuild_refs(&state);
        Ok(Self {
            root: root.to_path_buf(),
            state,
            lease_refs,
            work,
        })
    }

    pub fn save(&mut self) -> Result<(), Refusal> {
        save_state(&self.root, &self.state, &mut self.work)
    }

    pub fn stage_update(
        &mut self,
        segment: Ordinal,
        format: Format,
        path: &str,
        records: &[Record],
    ) -> Result<StagedUpdate, Refusal> {
        let old_root = self.state.root.clone();
        if segment.0 > u128::from(old_root.segments) {
            return Err(Refusal::Gap);
        }
        let append = segment.0 == u128::from(old_root.segments);
        let segments = old_root
            .segments
            .checked_add(u64::from(append))
            .ok_or(Refusal::Overflow)?;
        // The first update past 4^height also writes the new root.
        let pending_needed = usize::from(super::tree::height_for_segments(segments)?) + 1;
        if self.state.unselected.len().saturating_add(pending_needed) > MAX_PENDING_UNSELECTED_FILES
        {
            self.work.pending_budget_refusals += 1;
            return Err(Refusal::PendingBudgetFull);
        }
        let read_before = self.work.node_reads + self.work.unit_reads;
        let write_before = self.work.node_writes + self.work.unit_writes;
        let nodes_before = self.work.node_writes;
        let entry = write_unit(
            &self.root,
            DOMAIN,
            segment,
            format,
            path,
            records,
            &mut self.work,
        )?;
        let staged: Staged =
            match stage_put(&self.root, DOMAIN, &old_root, entry.clone(), &mut self.work) {
                Ok(staged) => staged,
                Err(error) => {
                    self.state.unselected.insert(entry.path.clone());
                    self.work.failed_selections += 1;
                    self.save()?;
                    return Err(error);
                }
            };
        let transition = transition_check(
            &self.root,
            DOMAIN,
            &old_root,
            &staged.candidate,
            segment,
            &mut self.work,
        );
        let verify = transition.and_then(|()| {
            verify_candidate(
                &self.root,
                DOMAIN,
                &staged.candidate,
                segment,
                records,
                &mut self.work,
            )
        });
        let hot_reads = (self.work.node_reads + self.work.unit_reads) - read_before;
        let hot_writes = (self.work.node_writes + self.work.unit_writes) - write_before;
        let path_pages_written = self.work.node_writes - nodes_before;
        self.work.update_reads += hot_reads;
        self.work.update_writes += hot_writes;
        self.work.update_path_pages_written += path_pages_written;
        if let Err(error) = verify {
            for page in &staged.created {
                self.state.unselected.insert(page.path.clone());
            }
            self.work.failed_selections += 1;
            let _ = self.save();
            return Err(error);
        }
        for page in &staged.created {
            self.state.unselected.insert(page.path.clone());
        }
        self.save()?;
        Ok(StagedUpdate {
            old_root,
            candidate: staged.candidate,
            superseded: staged.superseded,
            created: staged.created,
            leaf: entry,
            segment: segment.0,
            append,
            records: records.to_vec(),
            hot_reads,
            hot_writes,
            path_pages_written,
        })
    }

    pub fn select_update(&mut self, staged: StagedUpdate) -> Result<UpdateOutcome, Refusal> {
        if self.state.root != staged.old_root {
            self.work.failed_selections += 1;
            self.work.stale_selection_refusals += 1;
            return Err(Refusal::StaleSelection);
        }
        let read_before = self.work.node_reads + self.work.unit_reads;
        let checked = transition_check(
            &self.root,
            DOMAIN,
            &staged.old_root,
            &staged.candidate,
            Ordinal(staged.segment),
            &mut self.work,
        )
        .and_then(|()| {
            verify_candidate(
                &self.root,
                DOMAIN,
                &staged.candidate,
                Ordinal(staged.segment),
                &staged.records,
                &mut self.work,
            )
        });
        let select_reads = (self.work.node_reads + self.work.unit_reads) - read_before;
        self.work.update_reads += select_reads;
        if let Err(error) = checked {
            self.work.failed_selections += 1;
            self.save()?;
            return Err(error);
        }
        let mut superseded = staged.superseded;
        superseded.sort_by(|a, b| a.path.cmp(&b.path));
        for page in &superseded {
            if page.path == staged.candidate.root_path
                || staged.created.iter().any(|new| new.path == page.path)
            {
                return Err(Refusal::StaleSelection);
            }
            self.state
                .retired
                .entry(page.path.clone())
                .or_insert(RetireEntry {
                    digest: page.digest,
                    bytes: page.bytes,
                    kind: page.kind,
                    superseded_revision: staged.candidate.revision,
                });
        }
        for page in &staged.created {
            self.state.unselected.remove(&page.path);
        }
        self.state.root = staged.candidate.clone();
        self.save()?;
        self.work.selections += 1;
        Ok(UpdateOutcome {
            candidate: staged.candidate,
            superseded,
            created: staged.created,
            leaf: staged.leaf,
            segment: staged.segment,
            append: staged.append,
            hot_reads: staged.hot_reads + select_reads,
            hot_writes: staged.hot_writes,
            path_pages_written: staged.path_pages_written,
        })
    }

    pub fn retire_due(&mut self) -> Result<RetireOutcome, Refusal> {
        let mut outcome = RetireOutcome {
            checks: 0,
            deleted: 0,
            deferred: 0,
            bytes_freed: 0,
            remaining: 0,
        };
        let paths: Vec<String> = self.state.retired.keys().cloned().collect();
        let mut changed = false;
        for path in paths {
            self.work.retire_checks += 1;
            outcome.checks += 1;
            if self.lease_refs.contains_key(&path) {
                self.work.retire_deferred += 1;
                outcome.deferred += 1;
                continue;
            }
            let freed = remove_page(&self.root, &path, &mut self.work)?;
            self.state.retired.remove(&path);
            changed = true;
            outcome.deleted += 1;
            outcome.bytes_freed += freed;
        }
        outcome.remaining = self.state.retired.len();
        if changed {
            self.save()?;
        }
        Ok(outcome)
    }

    pub fn collect_unselected(&mut self) -> Result<UnselectedOutcome, Refusal> {
        let mut outcome = UnselectedOutcome {
            deleted: 0,
            deferred: 0,
            bytes_freed: 0,
            remaining: 0,
        };
        let paths: Vec<String> = self.state.unselected.iter().cloned().collect();
        let mut changed = false;
        let root_path = self.state.root.root_path.clone();
        for path in paths {
            if path == root_path || self.lease_refs.contains_key(&path) {
                outcome.deferred += 1;
                continue;
            }
            let freed = remove_page(&self.root, &path, &mut self.work)?;
            self.state.unselected.remove(&path);
            changed = true;
            outcome.deleted += 1;
            outcome.bytes_freed += freed;
        }
        outcome.remaining = self.state.unselected.len();
        if changed {
            self.save()?;
        }
        Ok(outcome)
    }

    pub fn set_policy(&mut self, policy: Policy) -> Result<(), Refusal> {
        self.state.policy = policy;
        self.save()
    }

    pub fn set_pins(&mut self, pins: Vec<Pin>, cursor: Token) -> Result<(), Refusal> {
        self.state.pins = pins;
        self.state.cursor = cursor;
        self.save()
    }

    pub fn set_abandoned(&mut self, id: u64, abandoned: bool) -> Result<(), Refusal> {
        let lease = self
            .state
            .leases
            .get_mut(&id)
            .ok_or(Refusal::UnknownLease(id))?;
        lease.abandoned = abandoned;
        self.work.abandoned_leases += 1;
        self.save()
    }
}

pub fn rebuild_refs(state: &LeaseState) -> BTreeMap<String, BTreeSet<u64>> {
    let mut refs: BTreeMap<String, BTreeSet<u64>> = BTreeMap::new();
    for (id, lease) in &state.leases {
        for path in lease.pages.keys() {
            refs.entry(path.clone()).or_default().insert(*id);
        }
    }
    refs
}
