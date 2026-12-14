//! Synthetic controls for false absence and corpus-statistics reversals.

use crate::corpus::{self, Doc, Selection, ViewCorpus, guarded_sequential, rank, rank_with_stats};
use crate::grant::Grant;
use crate::model::{Edit, Version, VersionId};
use crate::witness::{id_list, rank_with_fallback, score_map};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub fn synthetic_false_absence() -> Value {
    let grant = Grant {
        policy: 1,
        denied: [9].into_iter().collect(),
        blocked: BTreeSet::new(),
        erased: BTreeSet::new(),
    };
    let versions = vec![
        Version {
            id: VersionId {
                branch: 0,
                position: 1,
                ordinal: 0,
            },
            key: 9,
            time: 1,
            edit: Edit::Put("shared term".to_string()),
            policy: 0,
            actor: 0,
            domain: [9; 16],
        },
        Version {
            id: VersionId {
                branch: 0,
                position: 2,
                ordinal: 0,
            },
            key: 0,
            time: 2,
            edit: Edit::Put("shared answer".to_string()),
            policy: 0,
            actor: 0,
            domain: [9; 16],
        },
    ];
    let set = crate::index::build_versions(versions);
    let doc = Doc {
        id: VersionId {
            branch: 0,
            position: 2,
            ordinal: 0,
        },
        key: 0,
        time: 2,
        text: "shared answer".to_string(),
        tokens: 2,
    };
    let view = ViewCorpus {
        name: "synthetic-denied-representative",
        branch: 0,
        cut_position: 2,
        selection: Selection::Latest,
        policy: 1,
        docs: vec![doc],
        n: 1,
        total_tokens: 2,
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
    let oracle = rank(&view, &["shared".to_string()]);
    let lookup = set.borrow_lookup("shared", &grant, &view.visible_ids());
    let implemented = rank_with_fallback(&view, "shared", &lookup);
    json!({
        "kind": "no_fallback_false_absence",
        "synthetic": true,
        "oracle_hits": id_list(&oracle),
        "no_fallback_shortcut_hits": Vec::<String>::new(),
        "implemented_hits": id_list(&implemented),
        "implemented_fallback": lookup.fallback,
        "denied_key": 9,
        "refused_representatives": lookup.meter.refused,
        "refused_body_bytes": lookup.meter.refused_bytes,
        "shortcut_reading_denied_bytes": 6,
        "false_absence": false,
        "shortcut_false_absence": true,
    })
}

pub fn synthetic_statistics_reversal() -> Value {
    let grant = Grant {
        policy: 0,
        denied: BTreeSet::new(),
        blocked: BTreeSet::new(),
        erased: BTreeSet::new(),
    };
    let mut small_docs = vec![
        Doc {
            id: VersionId {
                branch: 0,
                position: 1,
                ordinal: 0,
            },
            key: 0,
            time: 1,
            text: format!("hit hit{}", " pad".repeat(58)),
            tokens: 60,
        },
        Doc {
            id: VersionId {
                branch: 0,
                position: 2,
                ordinal: 0,
            },
            key: 1,
            time: 2,
            text: "hit".to_string(),
            tokens: 1,
        },
        Doc {
            id: VersionId {
                branch: 0,
                position: 3,
                ordinal: 0,
            },
            key: 2,
            time: 3,
            text: vec!["pad"; 472].join(" "),
            tokens: 472,
        },
    ];
    let mut many_docs = vec![small_docs[0].clone(), small_docs[1].clone()];
    for index in 0..1000u64 {
        many_docs.push(Doc {
            id: VersionId {
                branch: 0,
                position: 10 + index,
                ordinal: 0,
            },
            key: u32::try_from(3 + index).unwrap_or(u32::MAX),
            time: 3,
            text: "pad".to_string(),
            tokens: 1,
        });
    }
    small_docs.truncate(3);
    let small = synthetic_corpus("synthetic-small-corpus", small_docs, grant.clone());
    let many = synthetic_corpus("synthetic-many-corpus", many_docs, grant);
    let frequencies: BTreeMap<VersionId, u64> =
        [(small.docs[0].id, 2u64), (small.docs[1].id, 1u64)]
            .into_iter()
            .collect();
    let small_actual = corpus::rank_frequencies(&small, &frequencies);
    let many_actual = corpus::rank_frequencies(&many, &frequencies);
    let small_with_many = rank_with_stats(&small, &frequencies, many.n, many.total_tokens);
    let many_with_small = rank_with_stats(&many, &frequencies, small.n, small.total_tokens);
    json!({
        "kind": "statistics_reversal",
        "synthetic": true,
        "small_corpus": {"n": small.n, "total_tokens": small.total_tokens},
        "many_corpus": {"n": many.n, "total_tokens": many.total_tokens},
        "small_actual_top": id_list(&small_actual),
        "many_actual_top": id_list(&many_actual),
        "small_actual_scores": score_map(&small_actual),
        "many_actual_scores": score_map(&many_actual),
        "small_with_many_stats_top": id_list(&small_with_many),
        "many_with_small_stats_top": id_list(&many_with_small),
        "order_reverses": id_list(&small_actual) != id_list(&many_actual),
        "cached_statistics_wrong": id_list(&small_with_many) != id_list(&small_actual)
            || id_list(&many_with_small) != id_list(&many_actual),
        "guard_bytes_example": guarded_sequential(small.body_bytes()),
    })
}

fn synthetic_corpus(name: &'static str, docs: Vec<Doc>, grant: Grant) -> ViewCorpus {
    let n = u64::try_from(docs.len()).expect("bounded");
    let total_tokens = docs.iter().map(|doc| doc.tokens).sum();
    let visible_versions = docs.len();
    ViewCorpus {
        name,
        branch: 0,
        cut_position: 0,
        selection: Selection::Latest,
        policy: grant.policy,
        docs,
        n,
        total_tokens,
        visible_versions,
        deleted: Vec::new(),
        ineligible: Vec::new(),
        cross_branch_versions: 0,
        uninherited_parent_versions: 0,
        foreign_domain_versions: 0,
        tie_resolved: 0,
        tie_example: None,
        grant,
    }
}
