use super::harness::{Harness, assert_outcome_equals};
use super::workload;
use qoredb::{
    BranchCut, Condition, Conflict, Cut, Operation, PageLimits, Selector, StoreId,
    TransactionRequest, TransactionStatus, VersionId,
};
use qoredb_reference::next::{Engine, IndexLayout, Pin};
use std::collections::BTreeMap;
use std::path::Path;

pub(super) fn run(mode: Option<IndexLayout>) {
    let dir = tempfile::tempdir().unwrap();
    let control_root = dir.path().join("control");
    let engine_root = dir.path().join("engine");
    let mut h = Harness::new(control_root, engine_root, mode);
    workload::run(&mut h);

    check_coverage(&h);
    check_outcomes(&mut h);
    check_gets(&mut h);
    check_feeds(&mut h);
    check_retries(&mut h);
    check_foreign(&mut h, &dir.path().join("foreign-engine"));

    let pins_before = [
        h.engine.pin("main", None).unwrap(),
        h.engine.pin("main", Some(workload::FORK)).unwrap(),
        h.engine.pin("side", None).unwrap(),
        h.engine.pin("side", Some(workload::FORK)).unwrap(),
    ];
    for pin in &pins_before {
        let json = serde_json::to_string(pin).unwrap();
        let decoded: Pin = serde_json::from_str(&json).unwrap();
        assert_eq!(&decoded, pin);
    }
    let json_before: Vec<String> = pins_before
        .iter()
        .map(|pin| serde_json::to_string(pin).unwrap())
        .collect();
    let cuts_before = [
        h.control.branch_pin("main", None).unwrap(),
        h.control.branch_pin("main", Some(workload::FORK)).unwrap(),
        h.control.branch_pin("side", None).unwrap(),
        h.control.branch_pin("side", Some(workload::FORK)).unwrap(),
    ];

    let mut h = h.reopen();
    let pins_after = [
        h.engine.pin("main", None).unwrap(),
        h.engine.pin("main", Some(workload::FORK)).unwrap(),
        h.engine.pin("side", None).unwrap(),
        h.engine.pin("side", Some(workload::FORK)).unwrap(),
    ];
    assert_eq!(pins_after, pins_before);
    let json_after: Vec<String> = pins_after
        .iter()
        .map(|pin| serde_json::to_string(pin).unwrap())
        .collect();
    assert_eq!(json_after, json_before);
    let cuts_after = [
        h.control.branch_pin("main", None).unwrap(),
        h.control.branch_pin("main", Some(workload::FORK)).unwrap(),
        h.control.branch_pin("side", None).unwrap(),
        h.control.branch_pin("side", Some(workload::FORK)).unwrap(),
    ];
    assert_eq!(cuts_after, cuts_before);

    check_outcomes(&mut h);
    check_gets(&mut h);
    check_feeds(&mut h);
    check_retries(&mut h);
}

fn guard_index(condition: &Condition) -> usize {
    match condition {
        Condition::Absent { .. } => 0,
        Condition::Version { .. } => 1,
        Condition::Unchanged { .. } => 2,
        Condition::Range { .. } => 3,
        Condition::Empty { .. } => 4,
        Condition::Head {} => 5,
    }
}

fn check_coverage(h: &Harness) {
    let mut satisfied = [false; 6];
    let mut violated = [false; 6];
    let (mut committed, mut read_only, mut conflicts) = (0usize, 0usize, 0usize);
    let (mut deletes, mut restores, mut multi_event) = (0usize, 0usize, 0usize);
    let mut write_conflict = false;
    for record in &h.records {
        match record.expected.status {
            TransactionStatus::Committed => {
                committed += 1;
                for condition in &record.request.conditions {
                    satisfied[guard_index(condition)] = true;
                }
            }
            TransactionStatus::ReadOnly => {
                read_only += 1;
                assert!(record.request.mutations.is_empty());
                for condition in &record.request.conditions {
                    satisfied[guard_index(condition)] = true;
                }
            }
            TransactionStatus::Conflict => {
                conflicts += 1;
                if let Some(Conflict::Condition { index }) = &record.expected.conflict {
                    violated[guard_index(&record.request.conditions[*index])] = true;
                }
                if matches!(&record.expected.conflict, Some(Conflict::Write { .. })) {
                    write_conflict = true;
                }
            }
        }
        if let Some(events) = &record.events {
            assert_eq!(events.len(), record.request.mutations.len());
            if record.request.mutations.len() > 1 {
                multi_event += 1;
            }
            for (ordinal, event) in events.iter().enumerate() {
                assert_eq!(
                    event.id,
                    VersionId {
                        transaction: record.expected.sequence.unwrap(),
                        ordinal: ordinal as u16,
                    }
                );
            }
            for mutation in &record.request.mutations {
                match &mutation.operation {
                    Operation::Delete { .. } => deletes += 1,
                    Operation::Restore { .. } => restores += 1,
                    Operation::Put { .. } => {}
                }
            }
        }
    }
    assert!(
        satisfied.iter().all(|seen| *seen),
        "missing satisfied guard"
    );
    assert!(violated.iter().all(|seen| *seen), "missing violated guard");
    assert!(committed > 0 && read_only > 0 && conflicts > 0 && write_conflict);
    assert!(deletes > 0 && restores > 0 && multi_event > 0);

    for id in ["dual/id", "m/01"] {
        let main = h.record("main", id);
        let side = h.record("side", id);
        assert_eq!(main.id, side.id);
        assert_eq!(main.decision.branch, "main");
        assert_eq!(side.decision.branch, "side");
        assert_ne!(main.request.mutations, side.request.mutations);
        assert_ne!(main.decision.events, side.decision.events);
        assert_ne!(
            main.decision.outcome.sequence,
            side.decision.outcome.sequence
        );
    }
}

fn check_outcomes(h: &mut Harness) {
    let records = h.records.clone();
    for record in &records {
        assert_eq!(
            h.control_outcome(&record.branch, &record.id),
            Some(record.expected.clone())
        );
        assert_eq!(
            h.engine.outcome(&record.branch, &record.id).unwrap(),
            Some(record.decision.clone())
        );
    }
    for branch in ["main", "side"] {
        assert_eq!(h.control_outcome(branch, "missing/request"), None);
        assert_eq!(h.engine.outcome(branch, "missing/request").unwrap(), None);
    }
}

fn check_gets(h: &mut Harness) {
    let mut entities = h.entities.clone();
    entities.insert("foreign/missing".into());
    let main_head = h.control.branch_pin("main", None).unwrap().sequence;
    let side_head = h.control.branch_pin("side", None).unwrap().sequence;
    let (mut tombstones, mut predecessors, mut prior_live) = (0usize, 0usize, 0usize);
    for (branch, start, head) in [
        ("main", 0u64, main_head),
        ("side", workload::FORK, side_head),
    ] {
        for sequence in start..=head {
            let (cut, pin) = h.pins_at(branch, Some(sequence));
            for entity in &entities {
                let expected = h
                    .control
                    .branch_point(&cut, entity, Selector::Latest)
                    .unwrap()
                    .map(|item| item.version);
                let got = h.engine.get(&pin, entity).unwrap();
                assert_eq!(got, expected, "get mismatch {branch}@{sequence} {entity}");
                if let Some(version) = &got {
                    if version.operation.is_deleted() {
                        tombstones += 1;
                    }
                    if version.predecessor.is_some() {
                        predecessors += 1;
                    }
                    if version.prior_live.is_some() {
                        prior_live += 1;
                    }
                }
            }
        }
    }
    assert!(tombstones > 0 && predecessors > 0 && prior_live > 0);

    let (old_cut, old_pin) = h.pins_at("main", Some(workload::FORK));
    let (_, side_fork_pin) = h.pins_at("side", Some(workload::FORK));
    let current_pin = h.engine.pin("main", None).unwrap();
    let side_now = h.engine.pin("side", None).unwrap();
    let old_alpha = h.engine.get(&old_pin, "doc/alpha").unwrap();
    let old_control = h
        .control
        .branch_point(&old_cut, "doc/alpha", Selector::Latest)
        .unwrap()
        .map(|item| item.version);
    let current_alpha = h.engine.get(&current_pin, "doc/alpha").unwrap();
    let side_old_alpha = h.engine.get(&side_fork_pin, "doc/alpha").unwrap();
    let side_now_alpha = h.engine.get(&side_now, "doc/alpha").unwrap();
    assert_eq!(old_alpha, old_control);
    assert_eq!(side_old_alpha, old_alpha);
    assert_ne!(old_alpha, current_alpha);
    assert_ne!(side_old_alpha, side_now_alpha);
}

fn check_feed(
    h: &mut Harness,
    branch: &str,
    pin_sequence: Option<u64>,
    after: u64,
    limit: usize,
    label: &str,
) {
    let (cut, pin) = h.pins_at(branch, pin_sequence);
    let full = h
        .control
        .branch_feed(
            &cut,
            0,
            PageLimits {
                rows: 256,
                ..PageLimits::default()
            },
        )
        .unwrap();
    assert!(full.next.is_none(), "{label}: control feed truncated");
    let expected: Vec<_> = full
        .items
        .iter()
        .filter(|tx| tx.sequence > after)
        .take(limit)
        .collect();
    let got = h.engine.feed(&pin, after, limit).unwrap();
    assert_eq!(got.len(), expected.len(), "{label}: feed length");
    for (decision, tx) in got.iter().zip(expected) {
        let record = h.record(&tx.origin, &tx.request_id);
        assert_eq!(decision.branch, tx.origin, "{label}: branch origin");
        assert_eq!(decision.outcome.request_id, tx.request_id);
        assert_eq!(decision.outcome.status, TransactionStatus::Committed);
        assert_eq!(decision.outcome.sequence, Some(tx.sequence));
        assert_eq!(decision.outcome.events as usize, tx.events.len());
        assert_outcome_equals(
            &decision.outcome,
            &record.expected,
            h.engine_store,
            h.control_store,
        );
        let versions: Vec<_> = tx
            .events
            .iter()
            .map(|event| event.version.clone())
            .collect();
        assert_eq!(decision.events, versions, "{label}: feed events");
        for (ordinal, event) in tx.events.iter().enumerate() {
            assert_eq!(
                event.version.id,
                VersionId {
                    transaction: tx.sequence,
                    ordinal: ordinal as u16,
                },
                "{label}: branch-local event ID"
            );
        }
    }
}

fn check_feeds(h: &mut Harness) {
    let main_head = h.control.branch_pin("main", None).unwrap().sequence;
    let side_head = h.control.branch_pin("side", None).unwrap().sequence;
    check_feed(h, "main", None, 0, 256, "main current");
    check_feed(h, "side", None, 0, 256, "side current");
    check_feed(h, "main", Some(workload::FORK), 0, 256, "main old cut");
    check_feed(h, "side", Some(workload::FORK), 0, 256, "side fork cut");
    check_feed(h, "main", Some(0), 0, 256, "main genesis");
    check_feed(h, "main", None, 3, 2, "main page after 3");
    check_feed(h, "side", None, 3, 2, "side page after 3");
    check_feed(h, "side", None, 0, 1, "side first");
    check_feed(h, "main", None, main_head, 16, "main after head");
    check_feed(h, "side", Some(9), 0, 256, "side at 9");

    let (side_cut, _) = h.pins_at("side", None);
    let ordered = h
        .control
        .branch_feed(
            &side_cut,
            0,
            PageLimits {
                rows: 256,
                ..PageLimits::default()
            },
        )
        .unwrap();
    assert_eq!(ordered.items.len() as u64, side_head);
    for tx in &ordered.items {
        if tx.sequence <= workload::FORK {
            assert_eq!(tx.origin, "main");
        } else {
            assert_eq!(tx.origin, "side");
        }
    }

    let side_pin = h.engine.pin("side", None).unwrap();
    let side_feed = h.engine.feed(&side_pin, 0, 256).unwrap();
    let copies: Vec<_> = side_feed
        .iter()
        .filter(|decision| decision.outcome.request_id == "m/01")
        .collect();
    assert_eq!(copies.len(), 2);
    assert_eq!(copies[0].branch, "main");
    assert_eq!(copies[1].branch, "side");
    assert_eq!(
        copies[0].events.as_slice(),
        h.record("main", "m/01").decision.events.as_slice()
    );
    assert_eq!(
        copies[1].events.as_slice(),
        h.record("side", "m/01").decision.events.as_slice()
    );

    let mut last: BTreeMap<(String, String), i64> = BTreeMap::new();
    let mut late_decrease = false;
    for branch in ["main", "side"] {
        let (cut, _) = h.pins_at(branch, None);
        let page = h
            .control
            .branch_feed(
                &cut,
                0,
                PageLimits {
                    rows: 256,
                    ..PageLimits::default()
                },
            )
            .unwrap();
        for tx in page.items {
            for event in tx.events {
                if let Some(time) = event.version.event_time {
                    let key = (tx.origin.clone(), event.version.entity.clone());
                    if last.get(&key).is_some_and(|prior| time < *prior) {
                        late_decrease = true;
                    }
                    last.insert(key, time);
                }
            }
        }
    }
    assert!(late_decrease, "workload did not contain a late event");
}

fn check_retries(h: &mut Harness) {
    for (branch, id) in [
        ("main", "m/01"),
        ("main", "m/read-head"),
        ("main", "m/c-version"),
        ("main", "m/oldcut"),
        ("main", "dual/id"),
        ("side", "s/01"),
        ("side", "s/c-version"),
        ("side", "s/read-head"),
        ("side", "dual/id"),
        ("side", "m/01"),
    ] {
        h.check_exact_retry(branch, id);
    }
}

fn check_foreign(h: &mut Harness, foreign_root: &Path) {
    let mut foreign = h.engine.pin("main", None).unwrap();
    foreign.store_id = StoreId([0x5a; 16]);
    assert_ne!(foreign.store_id, h.engine_store);
    let mut other = Engine::create(foreign_root).unwrap();
    let other_pin = other.pin("main", None).unwrap();
    assert_ne!(other_pin.store_id, h.engine_store);

    let read_request = TransactionRequest {
        request_id: "foreign/read".into(),
        conditions: vec![Condition::Head {}],
        mutations: Vec::new(),
    };
    let head_before = h.engine.pin("main", None).unwrap();
    for pin in [&foreign, &other_pin] {
        assert!(h.engine.get(pin, "doc/alpha").is_err());
        assert!(h.engine.feed(pin, 0, 4).is_err());
        assert!(h.engine.transact(pin, &read_request).is_err());
        assert_eq!(h.engine.outcome("main", "foreign/read").unwrap(), None);
        assert_eq!(h.engine.pin("main", None).unwrap(), head_before);
    }
    assert!(h.engine.fork("foreign-branch", &other_pin).is_err());

    let (main_zero, _) = h.pins_at("main", Some(0));
    let foreign_id = StoreId([0x5a; 16]);
    assert_ne!(foreign_id, h.control_store);
    assert!(
        h.control
            .transact(
                Cut {
                    store_id: foreign_id,
                    sequence: 0,
                },
                &read_request,
            )
            .is_err()
    );
    let foreign_cut = BranchCut {
        store_id: foreign_id,
        ..main_zero.clone()
    };
    assert!(
        h.control
            .branch_point(&foreign_cut, "doc/alpha", Selector::Latest)
            .is_err()
    );
    assert!(
        h.control
            .branch_feed(&foreign_cut, 0, PageLimits::default())
            .is_err()
    );

    let head = h.engine.pin("main", None).unwrap();
    let mut future = head.clone();
    future.sequence = head.sequence + 1;
    assert!(h.engine.get(&future, "doc/alpha").is_err());
    assert!(h.engine.feed(&future, 0, 4).is_err());
    assert!(h.engine.transact(&future, &read_request).is_err());
    assert_eq!(h.engine.outcome("main", "foreign/read").unwrap(), None);
    assert!(h.engine.pin("main", Some(head.sequence + 1)).is_err());
    assert!(
        h.control
            .branch_pin("main", Some(head.sequence + 1))
            .is_err()
    );
    assert!(h.engine.pin("missing-branch", None).is_err());
    assert!(h.control.branch_pin("missing-branch", None).is_err());

    let future_cut = BranchCut {
        sequence: head.sequence + 1,
        ..main_zero.clone()
    };
    assert!(
        h.control
            .branch_point(&future_cut, "doc/alpha", Selector::Latest)
            .is_err()
    );
    assert!(
        h.control
            .transact(
                Cut {
                    store_id: future_cut.store_id,
                    sequence: future_cut.sequence,
                },
                &read_request,
            )
            .is_err()
    );

    let mut unknown = head.clone();
    unknown.branch = "missing-branch".into();
    assert!(h.engine.get(&unknown, "doc/alpha").is_err());
    assert!(h.engine.feed(&unknown, 0, 4).is_err());
    assert!(h.engine.transact(&unknown, &read_request).is_err());
    assert_eq!(h.engine.outcome("main", "foreign/read").unwrap(), None);
    assert_eq!(h.control.outcome("foreign/read").unwrap(), None);
    drop(other);
}
