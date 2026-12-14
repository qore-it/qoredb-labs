//! Stable JSON summaries for views and per-scope index representations.

use crate::corpus::ViewCorpus;
use crate::index::IndexSet;
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};

pub fn view_value(corpus: &ViewCorpus) -> Value {
    let doc_ids: Vec<String> = corpus
        .docs
        .iter()
        .map(|doc| format!("{}:{}:{}", doc.id.key(), doc.key, doc.time))
        .collect();
    json!({
        "name": corpus.name,
        "branch": corpus.branch,
        "recorded_through": corpus.cut_position,
        "event_bound": match corpus.selection {
            crate::corpus::Selection::Latest=>None,
            crate::corpus::Selection::Effective(t)=>Some(t),
        },
        "selection": corpus.selection_label(),
        "policy": corpus.policy,
        "grant": {
            "policy": corpus.grant.policy,
            "denied": corpus.grant.denied.iter().copied().collect::<Vec<_>>(),
            "blocked": corpus.grant.blocked.iter().copied().collect::<Vec<_>>(),
            "erased": corpus.grant.erased.iter().copied().collect::<Vec<_>>(),
        },
        "documents": corpus.docs.len(),
        "n": corpus.n,
        "total_tokens": corpus.total_tokens,
        "visible_versions": corpus.visible_versions,
        "deleted_keys": corpus.deleted,
        "ineligible": corpus.ineligible.iter().map(|item| json!({
            "id": item.id.key(),
            "key": item.key,
            "reason": item.reason,
        })).collect::<Vec<_>>(),
        "cross_branch_versions": corpus.cross_branch_versions,
        "uninherited_parent_versions": corpus.uninherited_parent_versions,
        "foreign_domain_versions": corpus.foreign_domain_versions,
        "tie_resolved": corpus.tie_resolved,
        "tie_example": corpus.tie_example.as_ref().map(|tie| json!({
            "key": tie.key,
            "time": tie.time,
            "winner": tie.winner.key(),
            "loser": tie.loser.key(),
        })),
        "doc_ids_digest": sha256_hex(serde_json::to_string(&doc_ids).unwrap_or_default().as_bytes()),
    })
}

pub fn index_value(set: &IndexSet) -> Value {
    json!({
        "versions": set.stats.versions,
        "documents": set.stats.documents,
        "terms": set.stats.terms,
        "postings": set.stats.postings,
        "literal_dictionary_bytes": set.stats.literal_bytes,
        "literal_index_bytes": set.stats.literal_index_bytes(),
        "borrow_index_bytes": set.stats.borrow_index_bytes(),
        "saved_dictionary_bytes": set.stats.saved_dictionary_bytes(),
        "fingerprint_bits": crate::index::FINGERPRINT_BITS,
        "collision_buckets": set.stats.collision_buckets,
        "colliding_terms": set.stats.colliding_terms,
        "collision_pairs": set.stats.collision_pairs,
        "max_bucket": set.stats.max_bucket,
        "source_versions": set.source.len(),
    })
}

pub fn find<'a>(corpora: &'a [(&'static str, ViewCorpus)], name: &str) -> &'a ViewCorpus {
    &corpora
        .iter()
        .find(|(label, _)| *label == name)
        .expect("view name")
        .1
}
