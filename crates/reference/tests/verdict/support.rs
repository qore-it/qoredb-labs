use std::collections::BTreeMap;
use std::path::Path;

use qoredb::{
    CommitRequest, Cut, Mutation, PageLimits, Selector, Store, StoreInfo, StoreOptions,
    Transaction, TransactionOutcome, TransactionRequest, TransactionStatus, VersionId,
};
use qoredb_goals::synthesis::verdict::{self, Conflict as VerdictConflict};

use super::model::{BatchCase, Facts, Tx, collect_keys, lower, map_conflict};

pub struct SetupRecord {
    pub id: String,
    pub sequence: u64,
    pub mutations: Vec<Mutation>,
}

pub struct Run {
    pub setup: Vec<SetupRecord>,
    pub specs: Vec<Tx>,
    pub requests: Vec<TransactionRequest>,
    pub outcomes: Vec<TransactionOutcome>,
    pub base: u64,
    pub initial_head: u64,
}

impl Run {
    pub fn outcome(&self, id: &str) -> &TransactionOutcome {
        let index = self
            .specs
            .iter()
            .position(|spec| spec.id == id)
            .unwrap_or_else(|| panic!("missing request {id}"));
        &self.outcomes[index]
    }
}

fn collect_run_keys(run: &Run) -> Vec<String> {
    let setup: Vec<_> = run
        .setup
        .iter()
        .map(|record| record.mutations.clone())
        .collect();
    collect_keys(&setup, &run.specs)
}

pub fn execute_case(db: &Path, case: &BatchCase) -> (Store, Run) {
    let mut store = Store::create(db, StoreOptions::default()).unwrap();
    let mut setup_records = Vec::new();
    for (index, mutations) in case.setup.iter().enumerate() {
        let id = format!("setup/{index}");
        let receipt = store
            .commit(&CommitRequest {
                request_id: id.clone(),
                mutations: mutations.clone(),
            })
            .unwrap();
        assert_eq!(receipt.sequence, index as u64 + 1);
        assert_eq!(receipt.events as usize, mutations.len());
        setup_records.push(SetupRecord {
            id,
            sequence: receipt.sequence,
            mutations: mutations.clone(),
        });
    }
    let info = store.info().unwrap();
    let initial_head = info.head;
    let base = case.base.unwrap_or(initial_head);
    assert!(base <= initial_head);
    let base_cut = store.pin(Some(base)).unwrap();
    // These are fresh stores; the setup enumerates the entire initial key
    // space, not just a sample of positive matches in requested ranges.
    assert_eq!(
        info.events,
        case.setup.iter().map(|row| row.len() as u64).sum::<u64>()
    );
    let mut ids = std::collections::BTreeSet::new();
    for spec in &case.batch {
        assert!(ids.insert(&spec.id));
        assert!(store.outcome(&spec.id).unwrap().is_none());
    }
    let keys = collect_keys(&case.setup, &case.batch);
    let facts = Facts::capture(&store, initial_head, base, &keys);
    let lowered = lower(&facts, &case.batch);
    let report = verdict::solve(&lowered, initial_head).unwrap();
    assert_eq!(
        verdict::check_proposal(&lowered, initial_head, report.accepted)
            .unwrap()
            .as_ref(),
        Some(&report.decisions)
    );
    for i in 0..lowered.len() {
        let changed = report.accepted ^ (1u64 << i);
        assert!(
            verdict::check_proposal(&lowered, initial_head, changed)
                .unwrap()
                .is_none()
        );
    }
    let mut requests = Vec::new();
    let mut outcomes = Vec::new();
    for spec in &case.batch {
        let request = spec.request();
        let outcome = store.transact(base_cut, &request).unwrap();
        requests.push(request);
        outcomes.push(outcome);
    }
    assert_eq!(report.fallback, case.fallback, "fallback flag");
    assert_eq!(report.decisions.len(), case.batch.len(), "decision count");
    let mut commits = 0u64;
    for (index, (decision, (spec, outcome))) in report
        .decisions
        .iter()
        .zip(case.batch.iter().zip(&outcomes))
        .enumerate()
    {
        assert_eq!(outcome.request_id, spec.id);
        assert_eq!(outcome.store_id, info.store_id);
        assert_eq!(outcome.base, Some(base));
        assert_eq!(
            decision.conflict,
            outcome.conflict.map(map_conflict),
            "row {index} {} conflict",
            spec.id
        );
        assert_eq!(
            decision.checked_through, outcome.checked_through,
            "row {index} {} checked_through",
            spec.id
        );
        assert_eq!(
            decision.sequence, outcome.sequence,
            "row {index} {} sequence",
            spec.id
        );
        match outcome.status {
            TransactionStatus::Committed => {
                commits += 1;
                assert!(outcome.conflict.is_none());
                assert_eq!(outcome.sequence, Some(outcome.checked_through + 1));
                assert_eq!(outcome.events as usize, spec.mutations.len());
                assert!(!spec.mutations.is_empty());
            }
            TransactionStatus::ReadOnly => {
                assert!(outcome.conflict.is_none());
                assert!(outcome.sequence.is_none());
                assert_eq!(outcome.events, 0);
                assert!(spec.mutations.is_empty());
                assert!(!spec.conditions.is_empty());
            }
            TransactionStatus::Conflict => {
                assert!(outcome.sequence.is_none());
                assert_eq!(outcome.events, 0);
                match &decision.conflict {
                    Some(VerdictConflict::Condition(index)) => {
                        assert!(*index < spec.conditions.len());
                    }
                    Some(VerdictConflict::Write(index)) => {
                        assert!(*index < spec.mutations.len());
                    }
                    None => panic!("row {index} {} missing conflict", spec.id),
                }
            }
        }
    }
    assert_eq!(store.info().unwrap().head, initial_head + commits);
    (
        store,
        Run {
            setup: setup_records,
            specs: case.batch.clone(),
            requests,
            outcomes,
            base,
            initial_head,
        },
    )
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AuditSummary {
    pub pages: usize,
    pub transactions: usize,
    pub events: usize,
    pub logical_payload_bytes: u64,
}

#[derive(Default, Clone, Copy)]
struct Seen {
    latest: Option<VersionId>,
    live: Option<VersionId>,
    deleted: bool,
}

fn audit_summary(store: &Store, cut: Cut) -> AuditSummary {
    let mut summary = AuditSummary::default();
    let mut after = 0u64;
    let limits = PageLimits {
        rows: 1,
        ..Default::default()
    };
    loop {
        let page = store.audit_page(cut, after, limits).unwrap();
        assert_eq!(page.cut, cut);
        assert_eq!(page.after, after);
        summary.pages += 1;
        summary.transactions += page.transactions;
        summary.events += page.events;
        summary.logical_payload_bytes += page.logical_payload_bytes;
        match page.next {
            Some(next) => {
                assert!(next > after);
                after = next;
            }
            None => break,
        }
    }
    summary
}

fn verify_artifacts(store: &Store, run: &Run) -> AuditSummary {
    let mut expected: Vec<(u64, &str, &[Mutation])> = Vec::new();
    for (index, record) in run.setup.iter().enumerate() {
        assert_eq!(record.sequence, index as u64 + 1);
        expected.push((
            record.sequence,
            record.id.as_str(),
            record.mutations.as_slice(),
        ));
    }
    assert_eq!(run.initial_head, run.setup.len() as u64);
    let mut next = run.initial_head;
    for (spec, outcome) in run.specs.iter().zip(&run.outcomes) {
        if outcome.status == TransactionStatus::Committed {
            let sequence = outcome.sequence.unwrap();
            assert_eq!(sequence, next + 1);
            next = sequence;
            expected.push((sequence, spec.id.as_str(), spec.mutations.as_slice()));
        }
    }
    assert!(expected.windows(2).all(|pair| pair[0].0 < pair[1].0));
    let info = store.info().unwrap();
    let expected_head = expected.last().map_or(0, |row| row.0);
    let expected_events: usize = expected.iter().map(|row| row.2.len()).sum();
    let expected_bytes: u64 = expected
        .iter()
        .flat_map(|row| row.2.iter())
        .map(|mutation| mutation.operation.payload().map_or(0, str::len) as u64)
        .sum();
    assert_eq!(info.head, expected_head);
    assert_eq!(info.events, expected_events as u64);
    assert_eq!(info.logical_payload_bytes, expected_bytes);
    let cut = store.pin(None).unwrap();
    assert_eq!(cut.sequence, expected_head);

    let limits = PageLimits {
        rows: 1,
        ..Default::default()
    };
    let mut feed: Vec<Transaction> = Vec::new();
    let mut after = 0u64;
    loop {
        let page = store.feed(cut, after, limits).unwrap();
        assert_eq!(page.cut, cut);
        feed.extend(page.items);
        match page.next {
            Some(next) => {
                assert!(next > after);
                after = next;
            }
            None => break,
        }
    }
    assert_eq!(feed.len(), expected.len());
    let mut state: BTreeMap<String, Seen> = BTreeMap::new();
    let mut by_sequence: BTreeMap<u64, &Transaction> = BTreeMap::new();
    for (tx, (sequence, id, mutations)) in feed.iter().zip(&expected) {
        assert_eq!(tx.store_id, info.store_id);
        assert_eq!(tx.sequence, *sequence);
        assert_eq!(tx.request_id, *id);
        assert_eq!(tx.events.len(), mutations.len());
        by_sequence.insert(tx.sequence, tx);
        for (ordinal, (event, mutation)) in tx.events.iter().zip(mutations.iter()).enumerate() {
            assert_eq!(
                event.id,
                VersionId {
                    transaction: *sequence,
                    ordinal: ordinal as u16,
                }
            );
            assert_eq!(event.entity, mutation.entity);
            assert_eq!(event.event_time, mutation.event_time);
            assert_eq!(event.operation, mutation.operation);
            let seen = state.entry(mutation.entity.clone()).or_default();
            assert_eq!(event.predecessor, seen.latest);
            let prior_live = if mutation.operation.is_deleted() {
                seen.live
            } else {
                None
            };
            assert_eq!(event.prior_live, prior_live);
            if mutation.operation.is_deleted() {
                seen.deleted = true;
            } else {
                seen.live = Some(event.id);
                seen.deleted = false;
            }
            seen.latest = Some(event.id);
        }
    }
    for key in collect_run_keys(run) {
        let point = store.point(cut, &key, Selector::Latest).unwrap();
        match state.get(&key) {
            None => assert!(point.is_none(), "unexpected key {key}"),
            Some(seen) => {
                let version = point.unwrap_or_else(|| panic!("missing key {key}"));
                assert_eq!(Some(version.id), seen.latest, "latest {key}");
                assert_eq!(version.operation.is_deleted(), seen.deleted, "live {key}");
            }
        }
    }
    let mut live = BTreeMap::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = store
            .range(
                cut,
                cursor.as_deref(),
                PageLimits {
                    rows: 256,
                    ..Default::default()
                },
            )
            .unwrap();
        for version in page.items {
            assert!(!version.operation.is_deleted());
            live.insert(version.entity.clone(), version.id);
        }
        match page.next {
            Some(next) => {
                assert_ne!(cursor.as_deref(), Some(next.as_str()));
                cursor = Some(next);
            }
            None => break,
        }
    }
    let expected_live: BTreeMap<String, VersionId> = state
        .iter()
        .filter(|(_, seen)| !seen.deleted)
        .map(|(key, seen)| (key.clone(), seen.latest.unwrap()))
        .collect();
    assert_eq!(live, expected_live);

    for (spec, outcome) in run.specs.iter().zip(&run.outcomes) {
        if outcome.status == TransactionStatus::Committed {
            let sequence = outcome.sequence.unwrap();
            let tx = by_sequence.get(&sequence).unwrap();
            let before_cut = store.pin(Some(sequence - 1)).unwrap();
            let after_cut = store.pin(Some(sequence)).unwrap();
            for (ordinal, (mutation, event)) in spec.mutations.iter().zip(&tx.events).enumerate() {
                assert_eq!(event.id.ordinal as usize, ordinal);
                let before = store
                    .point(before_cut, &mutation.entity, Selector::Latest)
                    .unwrap();
                assert_eq!(before.as_ref().map(|version| version.id), event.predecessor);
                let after = store
                    .point(after_cut, &mutation.entity, Selector::Latest)
                    .unwrap()
                    .unwrap();
                assert_eq!(after.id, event.id);
                assert_eq!(after.operation, mutation.operation);
            }
        } else {
            assert!(
                !by_sequence.values().any(|tx| tx.request_id == spec.id),
                "noncommitted request {} has a feed position",
                spec.id
            );
        }
    }

    let summary = audit_summary(store, cut);
    assert_eq!(summary.transactions, expected.len());
    assert_eq!(summary.events, expected_events);
    assert_eq!(summary.logical_payload_bytes, expected_bytes);
    summary
}

fn retry_requests(store: &mut Store, run: &Run, info: StoreInfo) {
    let base_cut = store.pin(Some(run.base)).unwrap();
    for (request, outcome) in run.requests.iter().zip(&run.outcomes) {
        assert_eq!(
            store.outcome(&request.request_id).unwrap().as_ref(),
            Some(outcome)
        );
        let again = store.transact(base_cut, request).unwrap();
        assert_eq!(&again, outcome);
        assert_eq!(store.info().unwrap(), info);
    }
}

pub fn run_case(db: &Path, case: &BatchCase) -> Run {
    let (mut store, run) = execute_case(db, case);
    let summary = verify_artifacts(&store, &run);
    let info = store.info().unwrap();
    let final_cut = store.pin(None).unwrap();
    retry_requests(&mut store, &run, info);
    assert_eq!(store.info().unwrap(), info);
    assert_eq!(store.pin(None).unwrap(), final_cut);
    drop(store);
    let mut reopened = Store::open(db, StoreOptions::default()).unwrap();
    assert_eq!(reopened.info().unwrap(), info);
    assert_eq!(reopened.pin(None).unwrap(), final_cut);
    let summary_after = verify_artifacts(&reopened, &run);
    assert_eq!(summary_after, summary);
    retry_requests(&mut reopened, &run, info);
    assert_eq!(reopened.info().unwrap(), info);
    drop(reopened);
    run
}

pub fn audit_totals(store: &Store) -> AuditSummary {
    let cut = store.pin(None).unwrap();
    audit_summary(store, cut)
}
