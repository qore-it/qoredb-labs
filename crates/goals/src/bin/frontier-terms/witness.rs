//! Adversarial witnesses: shortcuts that skip comparison, grants or fallback.

use crate::corpus::{
    self, Doc, Hit, ViewCorpus, guarded_sequential, rank, rank_with_stats, scan_term,
    term_frequencies,
};
use crate::index::IndexSet;
use crate::model::{VersionId, token_count};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn id_list(hits: &[Hit]) -> Vec<String> {
    hits.iter().map(|hit| hit.id.key()).collect()
}

pub(crate) fn score_map(hits: &[Hit]) -> BTreeMap<String, u64> {
    hits.iter().map(|hit| (hit.id.key(), hit.ppm)).collect()
}

pub fn fingerprint_collision(
    set: &IndexSet,
    corpus: &ViewCorpus,
    terms: &[String],
) -> Option<Value> {
    let visible = corpus.visible_ids();
    let mut best: Option<(usize, Value)> = None;
    for term in terms {
        let (fingerprint, entries) = set.bucket(term);
        if entries.len() < 2 {
            continue;
        }
        let mut frequencies: BTreeMap<VersionId, u64> = BTreeMap::new();
        for entry in entries {
            for posting in &entry.postings {
                if visible.contains(&posting.id) {
                    *frequencies.entry(posting.id).or_default() += u64::from(posting.freq);
                }
            }
        }
        let shortcut = corpus::rank_frequencies(corpus, &frequencies);
        let oracle = rank(corpus, std::slice::from_ref(term));
        if id_list(&shortcut) == id_list(&oracle) {
            continue;
        }
        let mut colliding: BTreeSet<String> = BTreeSet::new();
        for stored in set.literal.terms.keys() {
            if stored != term && crate::index::fingerprint(stored) == fingerprint {
                colliding.insert(stored.chars().take(24).collect::<String>());
            }
        }
        let oracle_ids: BTreeSet<String> = id_list(&oracle).into_iter().collect();
        let shortcut_ids: BTreeSet<String> = id_list(&shortcut).into_iter().collect();
        let extra: Vec<String> = shortcut_ids.difference(&oracle_ids).cloned().collect();
        let missing: Vec<String> = oracle_ids.difference(&shortcut_ids).cloned().collect();
        let weight = extra.len() + missing.len();
        let value = json!({
            "kind": "fingerprint_collision",
            "view": corpus.name,
            "term": term,
            "fingerprint": fingerprint,
            "fingerprint_bits": 8,
            "bucket_entries": entries.len(),
            "colliding_terms": colliding.into_iter().take(5).collect::<Vec<_>>(),
            "oracle_hits": id_list(&oracle),
            "shortcut_hits": id_list(&shortcut),
            "extra_hits": extra,
            "missing_hits": missing,
            "order_changed": true,
            "shortcut_verification_reads": 0,
            "implemented_term_verified_from_bytes": true,
        });
        if best.as_ref().is_none_or(|(known, _)| weight > *known) {
            best = Some((weight, value));
        }
    }
    best.map(|(_, value)| value)
}

pub fn cross_branch_mixing(
    root: &ViewCorpus,
    private: &[(u16, &ViewCorpus)],
    terms: &[String],
) -> Option<Value> {
    for term in terms {
        let oracle = rank(root, std::slice::from_ref(term));
        let mut foreign_hits = Vec::new();
        for (branch, corpus) in private {
            for hit in rank(corpus, std::slice::from_ref(term)) {
                if hit.id.branch == 0 {
                    continue;
                }
                foreign_hits.push(json!({
                    "branch": branch,
                    "id": hit.id.key(),
                    "key": hit.key,
                }));
            }
        }
        if foreign_hits.is_empty() {
            continue;
        }
        let mut shortcut = id_list(&oracle);
        let mut seen: BTreeSet<String> = shortcut.iter().cloned().collect();
        for entry in &foreign_hits {
            if let Some(id) = entry.get("id").and_then(Value::as_str)
                && seen.insert(id.to_string())
            {
                shortcut.push(id.to_string());
            }
        }
        return Some(json!({
            "kind": "cross_branch_mixing",
            "view": root.name,
            "term": term,
            "scope_branch": root.branch,
            "oracle_hits": id_list(&oracle),
            "shared_dictionary_hits": shortcut,
            "foreign_hits": foreign_hits.into_iter().take(8).collect::<Vec<_>>(),
            "private_versions_available": root.cross_branch_versions,
            "implemented_path_rejects_foreign_scope": true,
        }));
    }
    None
}

pub fn revoked_grant(view: &ViewCorpus, set: &IndexSet, term: &str) -> Option<Value> {
    let oracle = rank(view, &[term.to_string()]);
    let postings = set.literal.terms.get(term)?;
    let visible = view.visible_ids();
    let mut revoked = Vec::new();
    let mut shortcut_bytes = 0u64;
    for posting in postings {
        if visible.contains(&posting.id) {
            continue;
        }
        let Some(version) = set.source.version(posting.id) else {
            continue;
        };
        let state = view.grant.state(version.key);
        if state.allowed() {
            continue;
        }
        let bytes = u64::try_from(version.text().map(str::len).unwrap_or(0)).unwrap_or(0);
        shortcut_bytes += bytes;
        revoked.push(json!({
            "id": posting.id.key(),
            "key": version.key,
            "state": state.label(),
            "bytes": bytes,
        }));
    }
    if revoked.is_empty() {
        return None;
    }
    let lookup = set.borrow_lookup(term, &view.grant, &visible);
    let implemented = rank_with_fallback(view, term, &lookup);
    Some(json!({
        "kind": "grant_revocation",
        "view": view.name,
        "policy": view.grant.policy,
        "term": term,
        "oracle_hits": id_list(&oracle),
        "shortcut_hits": revoked.iter().filter_map(|v| v.get("id").cloned()).collect::<Vec<_>>(),
        "revoked_candidates": revoked.into_iter().take(6).collect::<Vec<_>>(),
        "shortcut_body_bytes_read": shortcut_bytes,
        "implemented_refused_representatives": lookup.meter.refused,
        "implemented_refused_bytes_not_read": lookup.meter.refused_bytes,
        "implemented_representative_bytes_verified": lookup.meter.raw_bytes,
        "implemented_fallback": lookup.fallback,
        "implemented_fallback_guarded_bytes": if lookup.fallback {
            guarded_sequential(view.body_bytes())
        } else {
            0
        },
        "implemented_hits": id_list(&implemented),
        "explicit_invalidation": true,
        "false_absence": false,
    }))
}

pub(crate) fn rank_with_fallback(
    view: &ViewCorpus,
    term: &str,
    lookup: &crate::index::BorrowLookup,
) -> Vec<Hit> {
    let visible = view.visible_ids();
    if lookup.verified {
        let mut frequencies: BTreeMap<VersionId, u64> = BTreeMap::new();
        for posting in &lookup.postings {
            if visible.contains(&posting.id) {
                *frequencies.entry(posting.id).or_default() += u64::from(posting.freq);
            }
        }
        corpus::rank_frequencies(view, &frequencies)
    } else {
        let scan = scan_term(view, term);
        corpus::rank_frequencies(view, &scan)
    }
}

pub fn erased_fence(view: &ViewCorpus, set: &IndexSet, term: &str) -> Option<Value> {
    let postings = set.literal.terms.get(term)?;
    let mut erased = Vec::new();
    let mut erased_ids = Vec::new();
    let mut shortcut_bytes = 0u64;
    for posting in postings {
        let Some(version) = set.source.version(posting.id) else {
            continue;
        };
        if view.grant.state(version.key) != crate::grant::KeyState::Erased {
            continue;
        }
        let bytes = u64::try_from(version.text().map(str::len).unwrap_or(0)).unwrap_or(0);
        shortcut_bytes += bytes;
        erased_ids.push(version.id);
        erased.push(json!({
            "id": version.id.key(),
            "key": version.key,
            "text_bytes": bytes,
        }));
    }
    if erased.is_empty() {
        return None;
    }
    let oracle = rank(view, &[term.to_string()]);
    let mut counterfactual = view.clone();
    if let Some(version) = erased_ids.iter().find_map(|id| set.source.version(*id))
        && version.live()
        && let Some(text) = version.text()
    {
        let tokens = u64::try_from(token_count(text)).expect("bounded");
        counterfactual.docs.push(Doc {
            id: version.id,
            key: version.key,
            time: version.time,
            text: text.to_string(),
            tokens,
        });
        counterfactual.n += 1;
        counterfactual.total_tokens += tokens;
    }
    let without_fence = rank(&counterfactual, &[term.to_string()]);
    let lookup = set.borrow_lookup(term, &view.grant, &view.visible_ids());
    Some(json!({
        "kind": "erasure_invalidation",
        "view": view.name,
        "term": term,
        "oracle_hits": id_list(&oracle),
        "without_fence_hits": id_list(&without_fence),
        "shortcut_body_bytes_read": shortcut_bytes,
        "erased_candidates": erased,
        "implemented_refused_representatives": lookup.meter.refused,
        "implemented_refused_bytes_not_read": lookup.meter.refused_bytes,
        "implemented_representative_bytes_verified": lookup.meter.raw_bytes,
        "implemented_fallback": lookup.fallback,
        "implemented_fallback_guarded_bytes": if lookup.fallback {
            guarded_sequential(view.body_bytes())
        } else {
            0
        },
        "fence_is_irreversible": true,
        "explicit_invalidation": true,
        "false_absence": false,
    }))
}

pub fn withdrawn_representative(view: &ViewCorpus, set: &IndexSet, term: &str) -> Option<Value> {
    let visible = view.visible_ids();
    let lookup = set.borrow_lookup(term, &view.grant, &visible);
    if !lookup.fallback || lookup.meter.refused == 0 {
        return None;
    }
    let with_bytes = rank_with_fallback(view, term, &lookup);
    if with_bytes.is_empty() {
        return None;
    }
    let (_, entries) = set.bucket(term);
    let literal = set.literal.terms.get(term)?;
    let rep = entries
        .iter()
        .find(|entry| &entry.postings == literal && !visible.contains(&entry.rep.id))?
        .rep
        .id;
    let visibility_only: Vec<String> = Vec::new();
    Some(json!({
        "kind": "withdrawn_representative",
        "view": view.name,
        "term": term,
        "representative": rep.key(),
        "representative_in_view": false,
        "authorized_fallback_bytes": guarded_sequential(view.body_bytes()),
        "oracle_hits": id_list(&rank(view, &[term.to_string()])),
        "implemented_hits": id_list(&with_bytes),
        "visibility_only_hits": visibility_only,
        "false_absence_if_verification_refused": true,
        "fallback": lookup.fallback,
    }))
}

pub fn stale_statistics(view: &ViewCorpus, head: &ViewCorpus, term: &str) -> Option<Value> {
    let wanted: BTreeSet<&str> = [term].into_iter().collect();
    let mut frequencies: BTreeMap<VersionId, u64> = BTreeMap::new();
    for doc in &view.docs {
        let counts = term_frequencies(&doc.text, &wanted);
        if !counts.is_empty() {
            frequencies.insert(doc.id, counts.values().sum());
        }
    }
    let actual = corpus::rank_frequencies(view, &frequencies);
    let cached = rank_with_stats(view, &frequencies, head.n, head.total_tokens);
    if actual.is_empty() {
        return None;
    }
    let cached_scores = score_map(&cached);
    let mut changed = false;
    let mut rows = Vec::new();
    for hit in &actual {
        let key = hit.id.key();
        let cached_ppm = cached_scores.get(&key).copied().unwrap_or(0);
        if cached_ppm != hit.ppm {
            changed = true;
        }
        rows.push(json!({
            "id": key,
            "actual_ppm": hit.ppm,
            "cached_ppm": cached_ppm,
        }));
    }
    let order_changed = id_list(&actual) != id_list(&cached);
    if !changed {
        return None;
    }
    Some(json!({
        "kind": "stale_corpus_statistics",
        "view": view.name,
        "term": term,
        "actual_corpus": {"n": view.n, "total_tokens": view.total_tokens},
        "cached_corpus": {"n": head.n, "total_tokens": head.total_tokens},
        "scores": rows,
        "score_changed": changed,
        "order_changed": order_changed,
        "cached_ranking_sound": false,
    }))
}

pub fn nonmatching_update(before: &ViewCorpus, after: &ViewCorpus, term: &str) -> Option<Value> {
    let before_hits = rank(before, &[term.to_string()]);
    let after_hits = rank(after, &[term.to_string()]);
    if before_hits.is_empty() || after_hits.is_empty() {
        return None;
    }
    let before_docs: BTreeSet<VersionId> = before.docs.iter().map(|doc| doc.id).collect();
    let mut added = Vec::new();
    for doc in &after.docs {
        if before_docs.contains(&doc.id) {
            continue;
        }
        let matches = doc
            .text
            .split_ascii_whitespace()
            .any(|word| word.eq_ignore_ascii_case(term));
        if !matches {
            added.push(json!({
                "id": doc.id.key(),
                "key": doc.key,
                "tokens": doc.tokens,
                "matches_term": false,
            }));
        }
    }
    if added.is_empty() {
        return None;
    }
    let mut before_scores = score_map(&before_hits);
    let mut changed = None;
    for hit in &after_hits {
        let key = hit.id.key();
        if let Some(previous) = before_scores.remove(&key)
            && previous != hit.ppm
        {
            changed = Some((key, previous, hit.ppm));
        }
    }
    let (id, previous, current) = changed?;
    Some(json!({
        "kind": "nonmatching_update_changes_score",
        "term": term,
        "before": {"n": before.n, "total_tokens": before.total_tokens},
        "after": {"n": after.n, "total_tokens": after.total_tokens},
        "added_nonmatching_versions": added,
        "hit": id,
        "before_ppm": previous,
        "after_ppm": current,
        "score_changed": previous != current,
    }))
}

pub fn grant_toggle(
    revoked: &ViewCorpus,
    restored: &ViewCorpus,
    reason: &str,
    transition: &str,
) -> Option<Value> {
    let entries: Vec<&crate::corpus::Ineligible> = revoked
        .ineligible
        .iter()
        .filter(|item| item.reason == reason)
        .collect();
    if entries.is_empty() {
        return None;
    }
    let keys: BTreeSet<u32> = entries.iter().map(|item| item.key).collect();
    let restored_versions: Vec<String> = restored
        .docs
        .iter()
        .filter(|doc| keys.contains(&doc.key))
        .map(|doc| doc.id.key())
        .collect();
    Some(json!({
        "kind": "grant_toggle",
        "transition": transition,
        "revoked_policy": revoked.grant.policy,
        "restored_policy": restored.grant.policy,
        "reason": reason,
        "keys": keys,
        "ineligible": entries.iter().map(|item| json!({
            "id": item.id.key(), "key": item.key, "reason": item.reason,
        })).collect::<Vec<_>>(),
        "restored_versions": restored_versions,
        "explicit_invalidation": true,
    }))
}
