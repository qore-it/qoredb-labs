//! Literal and borrowed representation tests.

use crate::corpus::{ViewCorpus, materialize, scan_term};
use crate::grant::Grant;
use crate::index::*;
use crate::model::{Cut, Edit, History, Version, VersionId};
use std::collections::{BTreeMap, BTreeSet};

fn version(position: u64, key: u32, text: &str) -> Version {
    Version {
        id: VersionId {
            branch: 0,
            position,
            ordinal: 0,
        },
        key,
        time: i64::try_from(position).unwrap(),
        edit: Edit::Put(text.to_string()),
        policy: 0,
        actor: 0,
        domain: [5; 16],
    }
}

fn history(versions: Vec<Version>) -> History {
    let transactions = versions
        .iter()
        .map(|version| crate::model::Transaction {
            position: version.id.position,
            branch: 0,
            actor: 0,
            cut: Cut {
                epoch: 1,
                group: version.id.position - 1,
                through: version.id.position - 1,
                checkpoint: version.id.position + 1,
                commitment: "c".to_string(),
            },
            versions: vec![version.clone()],
        })
        .collect();
    History {
        domain: [5; 16],
        transactions,
        forks: Vec::new(),
        policies: Vec::new(),
        policy_tip: 0,
        max_position: versions.iter().map(|v| v.id.position).max().unwrap_or(0),
    }
}

fn corpus(history: &History, policy: u64) -> ViewCorpus {
    let grant = Grant::at(history, policy);
    materialize(
        history,
        &crate::corpus::View {
            name: "test",
            branch: 0,
            cut: history.max_position,
            selection: crate::corpus::Selection::Latest,
            scope: crate::corpus::GrantScope::Reenact(policy),
        },
    )
    .map(|mut corpus| {
        corpus.grant = grant;
        corpus
    })
    .unwrap()
}

#[test]
fn narrow_fingerprints_collide_but_full_bytes_disambiguate() {
    let mut seen: BTreeMap<u8, String> = BTreeMap::new();
    let mut pair = None;
    for suffix in 0..1_000 {
        let candidate = format!("term{suffix}");
        let fingerprint = fingerprint(&candidate);
        if let Some(other) = seen.get(&fingerprint) {
            pair = Some((other.clone(), candidate));
            break;
        }
        seen.insert(fingerprint, candidate);
    }
    let (first, second) = pair.expect("256 buckets force a collision");
    assert_ne!(first, second);
    assert_eq!(fingerprint(&first), fingerprint(&second));
    let set = build_versions(vec![version(1, 0, &first), version(2, 1, &second)]);
    assert!(set.stats.collision_buckets > 0);
    let history = history(vec![version(1, 0, &first), version(2, 1, &second)]);
    let view = corpus(&history, 0);
    let visible = view.visible_ids();
    let (_, entries) = set.bucket(&first);
    assert!(entries.len() >= 2);
    let lookup = set.borrow_lookup(&first, &view.grant, &visible);
    assert!(lookup.verified);
    assert_eq!(lookup.postings.len(), 1);
    assert_eq!(lookup.postings[0].id.position, 1);
    assert!(lookup.meter.pages >= 1);
}

#[test]
fn a_denied_representative_is_not_read_and_falls_back() {
    let history = History {
        domain: [5; 16],
        transactions: Vec::new(),
        forks: Vec::new(),
        policies: vec![crate::model::PolicyRecord {
            position: 1,
            id: 1,
            change: crate::model::PolicyChange::Deny(1, true),
        }],
        policy_tip: 1,
        max_position: 3,
    };
    let versions = vec![version(1, 1, "shared term"), version(2, 2, "shared other")];
    let set = build_versions(versions);
    let grant = Grant::at(&history, 1);
    let mut view = ViewCorpus {
        name: "denied",
        branch: 0,
        cut_position: 2,
        selection: crate::corpus::Selection::Latest,
        policy: 1,
        docs: Vec::new(),
        n: 0,
        total_tokens: 0,
        visible_versions: 2,
        deleted: Vec::new(),
        ineligible: Vec::new(),
        cross_branch_versions: 0,
        uninherited_parent_versions: 0,
        foreign_domain_versions: 0,
        tie_resolved: 0,
        tie_example: None,
        grant: grant.clone(),
    };
    view.docs.push(crate::corpus::Doc {
        id: VersionId {
            branch: 0,
            position: 2,
            ordinal: 0,
        },
        key: 2,
        time: 2,
        text: "shared other".to_string(),
        tokens: 2,
    });
    view.n = 1;
    view.total_tokens = 2;
    let visible = view.visible_ids();
    let lookup = set.borrow_lookup("shared", &grant, &visible);
    assert!(lookup.fallback);
    assert_eq!(lookup.meter.raw_bytes, 0);
    assert_eq!(lookup.meter.refused, 1);
    let scan = scan_term(&view, "shared");
    assert_eq!(scan.len(), 1);
    assert_eq!(scan.keys().next().copied().unwrap().position, 2);
}

#[test]
fn literal_and_borrowed_postings_agree_on_the_same_scope() {
    let versions = vec![
        version(1, 0, "red apple red"),
        version(2, 1, "red berry"),
        version(3, 2, "green"),
    ];
    let set = build_versions(versions);
    let visible: BTreeSet<VersionId> = (1..=3)
        .map(|position| VersionId {
            branch: 0,
            position,
            ordinal: 0,
        })
        .collect();
    let (literal, bytes) = set.literal_postings("red", &visible);
    let borrow = set.borrow_lookup("red", &Grant::at(&history(Vec::new()), 0), &visible);
    assert!(bytes > 0);
    assert!(borrow.verified);
    assert_eq!(literal, borrow.postings);
    assert_eq!(literal.len(), 2);
    assert_eq!(literal[0].freq, 2);
}

#[test]
fn a_withdrawn_representative_forces_authorized_fallback() {
    let versions = vec![version(1, 0, "berry red"), version(2, 1, "berry blue")];
    let set = build_versions(versions);
    let grant = Grant::at(&history(Vec::new()), 0);
    let visible: BTreeSet<VersionId> = [VersionId {
        branch: 0,
        position: 2,
        ordinal: 0,
    }]
    .into_iter()
    .collect();
    let lookup = set.borrow_lookup("berry", &grant, &visible);
    assert!(!lookup.verified && lookup.fallback);
    assert_eq!(lookup.meter.raw_bytes, 0);
    assert!(lookup.postings.is_empty());
    let eligible = history(vec![version(2, 1, "berry blue")]);
    let scan = scan_term(&corpus(&eligible, 0), "berry");
    assert_eq!(scan.keys().next().unwrap().position, 2);
}
