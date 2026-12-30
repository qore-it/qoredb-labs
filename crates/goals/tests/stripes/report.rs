//! Deterministic synthetic report for the striped-window-vote test.

use super::cost;
use super::evidence::{SplitError, SplitVote, assemble, split};
use super::history::{Cell, Edit, Machine, Request, Select, Verdict, WindowRecord, Write};
use super::oracle;
pub use super::recovery_study::recovery;
pub use super::study::masks;
use super::window::main_requests;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub fn fixture() -> (Machine, WindowRecord, SplitVote) {
    let seed = Machine::seed();
    let before = seed.clone();
    let requests = main_requests(&seed);
    let mut primary = seed;
    let record = primary.record(41, 1, &requests).expect("window");
    let oracle_decisions = oracle::verdicts(&oracle::seed(), before.head, before.policy, &requests)
        .expect("oracle verdicts");
    assert_eq!(record.entries.len(), oracle_decisions.len());
    for (entry, decision) in record.entries.iter().zip(oracle_decisions) {
        assert_eq!(entry.decision, decision);
        assert!(!entry.reused);
    }
    let vote = split(&record, 7, 3).expect("split vote");
    (before, record, vote)
}

pub fn outcomes() -> Value {
    let seed = Machine::seed();
    let requests = main_requests(&seed);
    let mut primary = seed.clone();
    let record = primary.record(41, 1, &requests).expect("window");
    let expected = [
        (Verdict::Committed, 2, 2),
        (Verdict::Conflict, 3, 0),
        (Verdict::Committed, 4, 1),
        (Verdict::Exists, 5, 0),
        (Verdict::ReadOnly, 6, 0),
        (Verdict::Committed, 7, 1),
        (Verdict::Committed, 8, 1),
        (Verdict::Committed, 9, 1),
    ];
    let mut counts = BTreeMap::<&str, u64>::new();
    for (index, (verdict, sequence, events)) in expected.into_iter().enumerate() {
        let entry = &record.entries[index];
        assert_eq!(entry.decision.verdict, verdict);
        assert_eq!(entry.decision.receipt.sequence, sequence);
        assert_eq!(entry.decision.receipt.events, events);
        let name = match verdict {
            Verdict::Committed => "committed",
            Verdict::Conflict => "conflict",
            Verdict::Exists => "exists",
            Verdict::ReadOnly => "read_only",
            Verdict::Policy => "policy",
        };
        *counts.entry(name).or_default() += 1;
    }
    assert_eq!(primary.head, 9);
    assert_eq!(
        primary.observe(0, "order/1", Select::Latest, 1),
        Cell::Absent
    );
    assert_eq!(
        primary.observe(0, "order/1", Select::Latest, 4).text(),
        Some("new")
    );
    assert!(matches!(
        primary.observe(0, "order/1", Select::Latest, 9),
        Cell::Deleted {
            id: super::history::VersionId { sequence: 9, .. },
            ..
        }
    ));
    assert_eq!(
        primary
            .observe(0, "inventory/stock", Select::Latest, 1)
            .text(),
        Some("available=1")
    );
    assert_eq!(
        primary
            .observe(0, "inventory/stock", Select::Latest, 9)
            .text(),
        Some("available=1")
    );

    let vote = split(&record, 7, 3).expect("split");
    let all = vote.fragments.iter().map(Some).collect::<Vec<_>>();
    assert_eq!(assemble(&all, &vote.binding).expect("assemble"), record);
    assert!(matches!(split(&record, 0, 3), Err(SplitError::Limit)));
    assert!(matches!(split(&record, 7, 2), Err(SplitError::Limit)));
    assert!(matches!(split(&record, 7, 4_000), Err(SplitError::Limit)));
    let mut missing = all.clone();
    missing[1] = None;
    assert!(matches!(
        assemble(&missing, &vote.binding),
        Err(SplitError::Missing)
    ));
    let mut tampered = vote.fragments.clone();
    tampered[2].payload[0] ^= 0xff;
    let slots = tampered.iter().map(Some).collect::<Vec<_>>();
    assert!(matches!(
        assemble(&slots, &vote.binding),
        Err(SplitError::Corrupt)
    ));
    let mut bad_digest = vote.fragments.clone();
    bad_digest[0].digest = "0".repeat(64);
    let slots = bad_digest.iter().map(Some).collect::<Vec<_>>();
    assert!(matches!(
        assemble(&slots, &vote.binding),
        Err(SplitError::Corrupt)
    ));

    let mut term2 = record.clone();
    term2.term = 2;
    let rival = split(&term2, 8, 3).expect("rival split");
    let mut switched = all.clone();
    switched[1] = Some(&rival.fragments[1]);
    assert!(matches!(
        assemble(&switched, &vote.binding),
        Err(SplitError::Corrupt)
    ));
    let attempt2 = split(&record, 77, 3).expect("attempt split");
    let mut switched_attempt = all.clone();
    switched_attempt[1] = Some(&attempt2.fragments[1]);
    assert!(matches!(
        assemble(&switched_attempt, &vote.binding),
        Err(SplitError::Corrupt)
    ));
    let mut switched_total = vote.fragments.clone();
    switched_total[1].total += 1;
    let slots = switched_total.iter().map(Some).collect::<Vec<_>>();
    assert!(matches!(
        assemble(&slots, &vote.binding),
        Err(SplitError::Corrupt)
    ));
    let mut reordered = record.clone();
    reordered.entries.swap(0, 1);
    let reordered_split = split(&reordered, 9, 3).expect("reordered split");
    let mut changed_order = all.clone();
    changed_order[0] = Some(&reordered_split.fragments[0]);
    assert!(matches!(
        assemble(&changed_order, &vote.binding),
        Err(SplitError::Corrupt)
    ));
    let mut child = record.clone();
    child.parent = 0;
    let child_vote = split(&child, 10, 3).expect("child split");
    let mut changed_parent = all.clone();
    changed_parent[0] = Some(&child_vote.fragments[0]);
    assert!(matches!(
        assemble(&changed_parent, &vote.binding),
        Err(SplitError::Corrupt)
    ));

    let mut retry = primary.clone();
    let retry_requests = vec![requests[0].clone(), requests[6].clone()];
    let retried = retry.apply_window(&retry_requests).expect("retry");
    assert!(retried.iter().all(|entry| entry.reused));
    assert_eq!(retried[0].decision, record.entries[0].decision);
    assert_eq!(retried[1].decision, record.entries[6].decision);
    assert_eq!(retry.head, primary.head);
    let mut changed = requests[0].clone();
    changed.writes[0].edit = Edit::Put("tampered".into());
    assert!(matches!(
        retry.apply_window(&[changed]),
        Err(super::history::Error::Mismatch)
    ));

    let mut alt_seed = Machine::seed();
    let mut alt_requests = main_requests(&alt_seed);
    alt_requests[1].id = 999;
    alt_requests[1].ranges.clear();
    let alt_pair = [alt_requests[0].clone(), alt_requests[1].clone()];
    let alt = alt_seed
        .record(41, 1, &alt_pair)
        .expect("missing dependency");
    assert_eq!(alt.entries[0].decision.verdict, Verdict::Committed);
    assert_eq!(alt.entries[1].decision.verdict, Verdict::Committed);
    let original_pair = &requests[..2];
    let mut original = Machine::seed();
    let original = original
        .record(41, 1, original_pair)
        .expect("ordered control");
    assert_eq!(original.entries[0].decision.verdict, Verdict::Committed);
    assert_eq!(original.entries[1].decision.verdict, Verdict::Conflict);

    let old = Machine::seed();
    let old_base = old.view(0, old.head);
    let old_request = Request {
        actor: 0,
        id: 301,
        base: old_base,
        points: vec![old.point_witness(0, old.head, "inventory/stock", Select::Latest)],
        ranges: vec![],
        writes: vec![Write {
            key: "order/old".into(),
            time: 20,
            edit: Edit::Put("stale".into()),
        }],
        unique: vec![],
    };
    let mut stale = Machine::seed();
    stale.change_policy(1);
    let stale_head = stale.head;
    let policy_record = stale
        .record(41, 1, std::slice::from_ref(&old_request))
        .expect("policy window");
    assert_eq!(policy_record.entries[0].decision.verdict, Verdict::Policy);
    let policy_oracle = oracle::verdicts(
        &oracle::seed(),
        stale_head,
        stale.policy,
        std::slice::from_ref(&old_request),
    )
    .expect("policy oracle");
    assert_eq!(policy_record.entries[0].decision, policy_oracle[0]);

    json!({
        "cases": record.entries.len(),
        "window_positions": record.entries.len(),
        "fresh_positions": record.entries.len(),
        "sequences": record.entries.iter().map(|e| e.decision.receipt.sequence).collect::<Vec<_>>(),
        "verdicts": counts,
        "decisions": record.entries.iter().map(|e| e.decision).collect::<Vec<_>>(),
        "oracle_matches": true,
        "pinned_reader": {"cut_1": "absent", "cut_4": "new", "cut_9": "deleted"},
        "retry": {"reused": true, "head_unchanged": true, "changed_intent_rejected": true},
        "omitted_dependency": {
            "original_checkout": "conflict",
            "without_shipping_range": "committed",
            "changed_intent_rejected": true
        },
        "split": {
            "stripes": 3,
            "payload_bytes": all.iter().map(|f| f.unwrap().payload.len()).sum::<usize>(),
            "missing_piece": "missing",
            "tampered_piece": "corrupt",
            "bad_digest_piece": "corrupt",
            "switched_term_piece": "corrupt",
            "switched_attempt_piece": "corrupt",
            "mixed_total_piece": "corrupt",
            "switched_order_piece": "corrupt",
            "switched_parent_piece": "corrupt",
            "invalid_attempt_zero": "limit",
            "two_stripes": "limit",
            "too_many_stripes": "limit"
        },
        "policy_change": {"stale_base_verdict": "policy", "oracle_matches": true}
    })
}

pub fn build(protocol_sha: &str, common_sha: &str) -> Value {
    let masks = masks();
    let outcomes = outcomes();
    let recovery = recovery();
    let cost = cost::build();
    json!({
        "schema": "qoredb-goals/stripes/v1",
        "protocol_sha256": protocol_sha,
        "common_protocol_sha256": common_sha,
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "marker": "QOREDB_STRIPES",
        "limits": "Finite local model and scalar oracle; not election, hardware timing, qualification or deployment.",
        "masks": masks,
        "outcomes": outcomes,
        "recovery": recovery,
        "cost": cost,
        "adoption_assumptions": [
            "authentic complete inventories and legal fenced ballots",
            "known base and predecessor with no skipped position",
            "selection evidence binds attempt, term, parent, policy and order digest",
            "two complete durable votes and two matching applications for ACK",
            "fragment union supplies candidate content only; adoption needs a fresh term",
            "policy and term changes reject stale attempts/messages"
        ]
    })
}
