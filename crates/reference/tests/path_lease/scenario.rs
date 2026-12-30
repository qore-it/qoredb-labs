//! Shared path-lease scenario types, records and stateful run helper.

use super::codec::Ordinal;
use super::controls::{PageEvent, UpdateEvent};
use super::format::{Format, Member, Record};
use super::lease::{Acquired, ReleaseOutcome};
use super::oracle::OracleReport;
use super::schema::{DOMAIN, LeaseWork};
use super::store::{Store, UpdateOutcome};
use super::tree::{LeafEntry, PageRef};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Default, Serialize)]
pub struct Checks {
    pub updates: u64,
    pub adds: u64,
    pub replacements: u64,
    pub height_changes: u64,
    pub reopens: u64,
    pub interrupted_before_selection: u64,
    pub interrupted_after_selection: u64,
    pub unselected_cleaned: u64,
    pub failed_selection_refusals: u64,
    pub acquisition_restarts: u64,
    pub borrow_budget_fills: u64,
    pub borrow_budget_refusals: u64,
    pub duplicate_release_checks: u64,
    pub abandoned_leased: u64,
    pub retired_pages: u64,
    pub retire_deferred_checks: u64,
    pub independent_subtree_checks: u64,
    pub independent_subtree_policy_checks: u64,
    pub copied_path_guard_refusals: u64,
    pub copied_node_suffix_guard: u64,
    pub pending_cap_refusals: u64,
    pub stage_cleanup_before_retry: u64,
    pub logical_pin_checks: u64,
    pub logical_cursor_resumes: u64,
    pub within_unit_token_checks: u64,
    pub multi_member_records_checked: u64,
    pub transaction_redeliveries: u64,
    pub transaction_members_redelivered: u64,
    pub caught_up_checks: u64,
    pub stale_token_checks: u64,
    pub foreign_token_checks: u64,
    pub policy_erasure_refusals: u64,
    pub policy_denial_refusals: u64,
    pub old_borrow_stale_disclosure_refusals: u64,
    pub whole_release_policy_refusals: u64,
    pub missing_selected_refusals: u64,
    pub corrupt_selected_refusals: u64,
    pub unleased_edge_refusals: u64,
    pub premature_free_counterexamples: u64,
    pub stale_acquisition_counterexamples: u64,
    pub pre_teardown_oracle_checks: u64,
    pub teardown_oracle_checks: u64,
    pub max_hot_update_reads: u64,
    pub max_hot_update_writes: u64,
    pub max_path_pages_written: u64,
}

pub struct ScenarioResult {
    pub value: Value,
    pub events: Vec<UpdateEvent>,
    pub reader_spans: Vec<(u64, u64)>,
    pub pre_teardown_oracle: OracleReport,
    pub teardown_oracle: OracleReport,
    pub flat_cumulative: u64,
    pub data_cumulative: u64,
    pub total_work: LeaseWork,
    pub checks: Checks,
    pub restarts: u64,
}

pub fn records() -> Vec<Record> {
    let mut all = Vec::new();
    for seq in 0..195u128 {
        let slot = seq % 5;
        all.push(Record {
            seq: Ordinal(seq),
            request: format!("pl-req-{seq:04}"),
            intent: format!("append-k{slot}-v{seq}"),
            members: vec![
                Member {
                    key: format!("k{slot}a"),
                    value: format!("va{seq}"),
                },
                Member {
                    key: format!("k{slot}b"),
                    value: format!("vb{seq}"),
                },
                Member {
                    key: format!("k{slot}c"),
                    value: format!("vc{seq}"),
                },
            ],
        });
    }
    all
}

pub fn segment_records(all: &[Record], segment: u128) -> Vec<Record> {
    let start = usize::try_from(segment * 3).expect("offset fits");
    all[start..start + 3].to_vec()
}

pub fn expected_pin(all: &[Record], through: usize) -> BTreeMap<String, String> {
    let mut state = BTreeMap::new();
    for record in &all[..through] {
        for member in &record.members {
            state.insert(member.key.clone(), member.value.clone());
        }
    }
    state
}

pub fn page_events(pages: &[PageRef], revision: u64) -> Vec<PageEvent> {
    pages
        .iter()
        .map(|page| PageEvent {
            path: page.path.clone(),
            bytes: page.bytes,
            revision,
        })
        .collect()
}

pub struct Run {
    pub root: PathBuf,
    pub store: Store,
    pub accumulated: LeaseWork,
    pub query_work: LeaseWork,
    pub units: Vec<LeafEntry>,
    pub events: Vec<UpdateEvent>,
    pub spans: Vec<(u64, u64)>,
    pub checks: Checks,
    pub flat_cumulative: u64,
    pub data_cumulative: u64,
    pub height_changes: Vec<Value>,
    pub restart_states: Vec<String>,
}

impl Run {
    pub fn create(
        root: &Path,
        store: Store,
        initial_pages: Vec<PageRef>,
        entry0: LeafEntry,
    ) -> Self {
        let revision = store.state.root.revision;
        let units = vec![entry0];
        let flat_cumulative = super::controls::flat_selector_bytes(&units, 1, DOMAIN);
        let data_cumulative = super::controls::unit_data_bytes(&units);
        Self {
            root: root.to_path_buf(),
            store,
            accumulated: LeaseWork::default(),
            query_work: LeaseWork::default(),
            units,
            events: vec![UpdateEvent {
                revision,
                superseded: Vec::new(),
                created: page_events(&initial_pages, revision),
            }],
            spans: Vec::new(),
            checks: Checks::default(),
            flat_cumulative,
            data_cumulative,
            height_changes: Vec::new(),
            restart_states: Vec::new(),
        }
    }

    pub fn reopen(&mut self, label: &str) {
        self.accumulated.add(&self.store.work);
        self.store = Store::open(&self.root, DOMAIN).expect("reopen path-lease state");
        self.checks.reopens += 1;
        self.restart_states.push(label.to_owned());
    }

    pub fn record_event(&mut self, outcome: &UpdateOutcome) {
        let revision = outcome.candidate.revision;
        self.events.push(UpdateEvent {
            revision,
            superseded: page_events(&outcome.superseded, revision),
            created: page_events(&outcome.created, revision),
        });
        let index = usize::try_from(outcome.segment).expect("segment index");
        if outcome.append {
            self.units.push(outcome.leaf.clone());
        } else if index < self.units.len() {
            self.units[index] = outcome.leaf.clone();
        } else {
            panic!("replacement index missing");
        }
        assert_eq!(self.units.len() as u64, outcome.candidate.segments);
        self.flat_cumulative += super::controls::flat_selector_bytes(&self.units, revision, DOMAIN);
        self.data_cumulative += super::controls::unit_data_bytes(&self.units);
        self.checks.updates += 1;
        self.checks.max_hot_update_reads = self.checks.max_hot_update_reads.max(outcome.hot_reads);
        self.checks.max_hot_update_writes =
            self.checks.max_hot_update_writes.max(outcome.hot_writes);
        self.checks.max_path_pages_written = self
            .checks
            .max_path_pages_written
            .max(outcome.path_pages_written);
        if outcome.append {
            self.checks.adds += 1;
        } else {
            self.checks.replacements += 1;
        }
    }

    pub fn update(
        &mut self,
        all: &[Record],
        segment: u128,
        format: Format,
        path: &str,
    ) -> UpdateOutcome {
        let old_height = self.store.state.root.height;
        let records = segment_records(all, segment);
        let (outcome, retire, unselected) = self
            .store
            .full_update(Ordinal(segment), format, path, &records)
            .expect("path-copy update");
        if retire.deferred > 0 {
            self.checks.retire_deferred_checks += 1;
        }
        self.checks.retired_pages += retire.deleted;
        self.checks.unselected_cleaned += unselected.deleted;
        self.record_event(&outcome);
        if outcome.candidate.height > old_height {
            self.checks.height_changes += 1;
            self.height_changes.push(serde_json::json!({
                "second_segment": segment,
                "revision": outcome.candidate.revision,
                "height": outcome.candidate.height,
                "units": outcome.candidate.segments
            }));
        }
        outcome
    }

    pub fn acquire(&mut self, segment: u128, label: &str) -> Acquired {
        let acquired = self
            .store
            .acquire_path(Ordinal(segment), label)
            .expect("path acquisition");
        assert_eq!(acquired.target_segment, segment);
        acquired
    }

    pub fn release(&mut self, handle: u64) -> ReleaseOutcome {
        let start = self
            .store
            .state
            .leases
            .get(&handle)
            .map(|lease| lease.revision);
        let end = self.store.state.root.revision;
        let outcome = self.store.release(handle).expect("release lease");
        if outcome.existed
            && let Some(start) = start
        {
            self.spans.push((start, end));
        }
        let retire = self.store.retire_due().expect("retire after release");
        self.checks.retired_pages += retire.deleted;
        if retire.deferred > 0 {
            self.checks.retire_deferred_checks += 1;
        }
        outcome
    }

    pub fn pre_teardown_readers(&self) -> Vec<Value> {
        self.store
            .state
            .leases
            .iter()
            .map(|(id, lease)| {
                serde_json::json!({
                    "handle": id,
                    "label": lease.label,
                    "revision": lease.revision,
                    "target_segment": lease.target_segment,
                    "pages": lease.pages.len(),
                    "abandoned": lease.abandoned
                })
            })
            .collect()
    }
}

pub fn run() -> ScenarioResult {
    super::scenario_flow::run()
}
