//! Selection, scoring and grant tests for the corpus model.

use crate::corpus::*;
use crate::model::{
    Cut, Edit, History, PolicyChange, PolicyRecord, Transaction, Version, VersionId,
};

fn version(position: u64, ordinal: u16, key: u32, time: i64, text: &str) -> Version {
    Version {
        id: VersionId {
            branch: 0,
            position,
            ordinal,
        },
        key,
        time,
        edit: Edit::Put(text.to_string()),
        policy: 0,
        actor: 0,
        domain: [7; 16],
    }
}

fn transaction(position: u64, versions: Vec<Version>) -> Transaction {
    Transaction {
        position,
        branch: 0,
        actor: 0,
        cut: Cut {
            epoch: 1,
            group: position - 1,
            through: position - 1,
            checkpoint: position + 1,
            commitment: "x".to_string(),
        },
        versions,
    }
}

fn history(transactions: Vec<Transaction>) -> History {
    History {
        domain: [7; 16],
        transactions,
        forks: Vec::new(),
        policies: Vec::new(),
        policy_tip: 0,
        max_position: 3,
    }
}

#[test]
fn latest_and_effective_selection_disagree_after_a_late_correction() {
    let history = history(vec![
        transaction(1, vec![version(1, 0, 0, 100, "red apple")]),
        transaction(2, vec![version(2, 0, 0, 50, "blue berry")]),
    ]);
    let latest = materialize(
        &history,
        &View {
            name: "latest",
            branch: 0,
            cut: 2,
            selection: Selection::Latest,
            scope: GrantScope::Current,
        },
    )
    .unwrap();
    let effective = materialize(
        &history,
        &View {
            name: "effective",
            branch: 0,
            cut: 2,
            selection: Selection::Effective(100),
            scope: GrantScope::Current,
        },
    )
    .unwrap();
    assert_eq!(latest.docs[0].text, "blue berry");
    assert_eq!(effective.docs[0].text, "red apple");
    assert_ne!(latest.docs[0].id, effective.docs[0].id);
    let mut at = View {
        name: "earlier",
        branch: 0,
        cut: 2,
        selection: Selection::Effective(75),
        scope: GrantScope::Current,
    };
    assert_eq!(materialize(&history, &at).unwrap().docs[0].id.position, 2);
    at.cut = 1;
    assert!(materialize(&history, &at).unwrap().docs.is_empty());
}

#[test]
fn an_effective_time_tie_prefers_the_later_position() {
    let history = history(vec![
        transaction(1, vec![version(1, 0, 0, 20, "first tie")]),
        transaction(2, vec![version(2, 0, 0, 20, "later tie")]),
    ]);
    let corpus = materialize(
        &history,
        &View {
            name: "tie",
            branch: 0,
            cut: 2,
            selection: Selection::Effective(20),
            scope: GrantScope::Current,
        },
    )
    .unwrap();
    assert_eq!(corpus.docs.len(), 1);
    assert_eq!(corpus.docs[0].text, "later tie");
    assert_eq!(corpus.docs[0].id.position, 2);
    assert_eq!(corpus.tie_resolved, 1);
    assert!(corpus.tie_example.is_some());
}

#[test]
fn erasure_applies_to_older_policy_pins() {
    let history = History {
        domain: [7; 16],
        transactions: vec![
            transaction(1, vec![version(1, 0, 0, 100, "red apple")]),
            transaction(2, vec![version(2, 0, 1, 100, "red berry")]),
        ],
        forks: Vec::new(),
        policies: vec![PolicyRecord {
            position: 3,
            id: 3,
            change: PolicyChange::Erase(1),
        }],
        policy_tip: 3,
        max_position: 3,
    };
    let pinned = materialize(
        &history,
        &View {
            name: "pinned",
            branch: 0,
            cut: 2,
            selection: Selection::Latest,
            scope: GrantScope::Current,
        },
    )
    .unwrap();
    assert!(pinned.grant.erased.contains(&1));
    assert_eq!(pinned.docs.len(), 1);
    assert_eq!(pinned.ineligible.len(), 1);
    assert_eq!(pinned.ineligible[0].reason, "erased");
}

#[test]
fn ranking_uses_exact_cross_products_and_breaks_ties_by_key() {
    let history = history(vec![transaction(
        1,
        vec![
            version(1, 0, 0, 10, "red red"),
            version(1, 1, 1, 10, "red"),
            version(1, 2, 2, 10, "blue"),
        ],
    )]);
    let corpus = materialize(
        &history,
        &View {
            name: "rank",
            branch: 0,
            cut: 1,
            selection: Selection::Latest,
            scope: GrantScope::Current,
        },
    )
    .unwrap();
    assert_eq!(corpus.n, 3);
    assert_eq!(corpus.total_tokens, 4);
    let hits = rank(&corpus, &["red".to_string()]);
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].freq, 2);
    assert_eq!(hits[1].freq, 1);
    assert!(hits[0].num * hits[1].den > hits[1].num * hits[0].den);
}

#[test]
fn a_nonmatching_document_changes_the_score() {
    let base = history(vec![transaction(1, vec![version(1, 0, 0, 10, "red")])]);
    let corpus = materialize(
        &base,
        &View {
            name: "one",
            branch: 0,
            cut: 1,
            selection: Selection::Latest,
            scope: GrantScope::Current,
        },
    )
    .unwrap();
    let before = rank(&corpus, &["red".to_string()])[0].ppm;
    let extended = history(vec![
        transaction(1, vec![version(1, 0, 0, 10, "red")]),
        transaction(2, vec![version(2, 0, 5, 10, "green green green green")]),
    ]);
    let corpus = materialize(
        &extended,
        &View {
            name: "two",
            branch: 0,
            cut: 2,
            selection: Selection::Latest,
            scope: GrantScope::Current,
        },
    )
    .unwrap();
    let after = rank(&corpus, &["red".to_string()])[0].ppm;
    assert_ne!(before, after);
}

#[test]
fn exact_scan_finds_every_conjunction_term() {
    let history = history(vec![transaction(
        1,
        vec![
            version(1, 0, 0, 10, "red apple"),
            version(1, 1, 1, 10, "red berry"),
            version(1, 2, 2, 10, "apple berry"),
        ],
    )]);
    let corpus = materialize(
        &history,
        &View {
            name: "scan",
            branch: 0,
            cut: 1,
            selection: Selection::Latest,
            scope: GrantScope::Current,
        },
    )
    .unwrap();
    let hits = rank(&corpus, &["red".to_string(), "berry".to_string()]);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].key, 1);
}
