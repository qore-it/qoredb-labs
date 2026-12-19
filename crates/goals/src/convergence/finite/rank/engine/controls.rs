//! Corrupted, stale, withheld and unavailable controls for the rank probe.

use super::index::{Entry, Index, SIDE_POSITIONS, coverage_digest};
use super::model::{Authority, Doc, Meter, Outcome, words};
use super::query::{TermMode, oracle, query, shortcut_literal};
use serde_json::{Value, json};

fn matching_entry<'a>(index: &'a Index, docs: &[Doc], term: &str) -> Option<&'a Entry> {
    for entry in index.bucket(term) {
        if let Some(doc) = docs.iter().find(|doc| doc.id == entry.rep.id)
            && let Some(word) = doc.text.get(entry.rep.start..entry.rep.end)
            && word.eq_ignore_ascii_case(term)
        {
            return Some(entry);
        }
    }
    None
}

fn same_hits(outcome: &Outcome, expected: &[super::model::Hit]) -> bool {
    outcome.hits() == Some(expected)
}

pub(crate) fn run_controls(docs: &[Doc], visible: u64, meter: &mut Meter) -> Value {
    let authority = Authority::all();
    let base = Index::build(docs, visible);
    let Some(term) = base.literal.keys().next().cloned() else {
        return json!({"available": false, "controls_digest": "none"});
    };
    let expected = oracle(docs, visible, std::slice::from_ref(&term), Some(&authority));
    let expected_hits = expected.hits().unwrap_or(&[]).to_vec();
    let mut missing_posting_detected = false;
    let mut corrupted_coverage_detected = false;
    let mut lost_coverage_detected = false;
    let mut without_fallback_mismatches = 0u64;

    if let Some(target) = base
        .literal
        .get(&term)
        .and_then(|postings| postings.first())
        .map(|posting| posting.id)
    {
        let mut broken = base.clone();
        if let Some(postings) = broken.literal.get_mut(&term) {
            postings.retain(|posting| posting.id != target);
        }
        let before = meter.corrupted_coverage;
        let outcome = query(
            docs,
            visible,
            Some(&broken),
            TermMode::Literal,
            std::slice::from_ref(&term),
            Some(&authority),
            meter,
        );
        if same_hits(&outcome, &expected_hits) && meter.corrupted_coverage > before {
            missing_posting_detected = true;
            meter.control_missing_posting_detected =
                meter.control_missing_posting_detected.saturating_add(1);
        }
        let shortcut = shortcut_literal(
            &broken,
            docs,
            visible,
            std::slice::from_ref(&term),
            Some(&authority),
        );
        if shortcut != expected_hits {
            without_fallback_mismatches += 1;
            meter.control_without_fallback_mismatches =
                meter.control_without_fallback_mismatches.saturating_add(1);
        }
    }

    {
        let mut broken = base.clone();
        broken.coverage_digest = "0".repeat(64);
        let before = meter.corrupted_coverage;
        let outcome = query(
            docs,
            visible,
            Some(&broken),
            TermMode::Literal,
            std::slice::from_ref(&term),
            Some(&authority),
            meter,
        );
        if same_hits(&outcome, &expected_hits) && meter.corrupted_coverage > before {
            corrupted_coverage_detected = true;
            meter.control_corrupted_coverage_detected =
                meter.control_corrupted_coverage_detected.saturating_add(1);
        }
    }

    {
        let mut broken = base.clone();
        broken.literal.remove(&term);
        for terms in broken.covered.values_mut() {
            terms.remove(&term);
        }
        broken.coverage_digest = coverage_digest(broken.through, &broken.covered);
        let before = meter.corrupted_coverage;
        let outcome = query(
            docs,
            visible,
            Some(&broken),
            TermMode::Literal,
            std::slice::from_ref(&term),
            Some(&authority),
            meter,
        );
        if same_hits(&outcome, &expected_hits) && meter.corrupted_coverage > before {
            lost_coverage_detected = true;
            meter.control_lost_coverage_detected =
                meter.control_lost_coverage_detected.saturating_add(1);
        }
        let shortcut = shortcut_literal(
            &broken,
            docs,
            visible,
            std::slice::from_ref(&term),
            Some(&authority),
        );
        if shortcut != expected_hits {
            without_fallback_mismatches += 1;
            meter.control_without_fallback_mismatches =
                meter.control_without_fallback_mismatches.saturating_add(1);
        }
    }

    let previous = visible.saturating_sub(SIDE_POSITIONS);
    let side = Index::build(docs, previous);
    let suffix_term = docs
        .iter()
        .filter(|doc| doc.id.position > previous && doc.id.position <= visible)
        .find_map(|doc| words(&doc.text).into_iter().next().map(|word| word.norm))
        .unwrap_or_else(|| term.clone());
    let suffix_expected = oracle(
        docs,
        visible,
        std::slice::from_ref(&suffix_term),
        Some(&authority),
    )
    .hits()
    .unwrap_or(&[])
    .to_vec();
    let before_suffix = meter.suffix_answers;
    let suffix_outcome = query(
        docs,
        visible,
        Some(&side),
        TermMode::Literal,
        std::slice::from_ref(&suffix_term),
        Some(&authority),
        meter,
    );
    let stale_suffix_matched =
        same_hits(&suffix_outcome, &suffix_expected) && meter.suffix_answers > before_suffix;
    let stale_suffix_without_scan_mismatches = u64::from(
        shortcut_literal(
            &side,
            docs,
            visible,
            std::slice::from_ref(&suffix_term),
            Some(&authority),
        ) != suffix_expected,
    );
    if stale_suffix_without_scan_mismatches > 0 {
        meter.control_stale_suffix_without_scan_mismatches = meter
            .control_stale_suffix_without_scan_mismatches
            .saturating_add(stale_suffix_without_scan_mismatches);
    }

    let mut withheld_refusals = 0u64;
    let mut withheld_bytes = 0u64;
    let mut denied_refusals = 0u64;
    let mut denied_bytes = 0u64;
    if let Some(entry) = matching_entry(&base, docs, &term) {
        let rep = entry.rep.id;
        let mut withheld_authority = Authority::all();
        withheld_authority.withheld.insert(rep);
        let withheld_oracle = oracle(
            docs,
            visible,
            std::slice::from_ref(&term),
            Some(&withheld_authority),
        );
        let before = meter.withheld_refusals;
        let before_bytes = meter.withheld_bytes_not_read;
        let outcome = query(
            docs,
            visible,
            Some(&base),
            TermMode::Borrow,
            std::slice::from_ref(&term),
            Some(&withheld_authority),
            meter,
        );
        if outcome.hits() == withheld_oracle.hits() && meter.withheld_refusals > before {
            withheld_refusals = meter.withheld_refusals - before;
            withheld_bytes = meter.withheld_bytes_not_read.saturating_sub(before_bytes);
            meter.control_withheld_representatives = meter
                .control_withheld_representatives
                .saturating_add(withheld_refusals);
        }

        let mut denied_authority = Authority::all();
        denied_authority.denied_keys.insert(rep.key);
        let denied_oracle = oracle(
            docs,
            visible,
            std::slice::from_ref(&term),
            Some(&denied_authority),
        );
        let before = meter.denied_refusals;
        let before_bytes = meter.denied_bytes_not_read;
        let outcome = query(
            docs,
            visible,
            Some(&base),
            TermMode::Borrow,
            std::slice::from_ref(&term),
            Some(&denied_authority),
            meter,
        );
        if outcome.hits() == denied_oracle.hits() && meter.denied_refusals > before {
            denied_refusals = meter.denied_refusals - before;
            denied_bytes = meter.denied_bytes_not_read.saturating_sub(before_bytes);
            meter.control_denied_representatives = meter
                .control_denied_representatives
                .saturating_add(denied_refusals);
        }
    }

    let mut unavailable_dictionary_fallbacks = 0u64;
    let mut missing_authority_unavailable = false;
    let mut unavailable = base.clone();
    unavailable.dictionary_available = false;
    let before = meter.unavailable_dictionary;
    let outcome = query(
        docs,
        visible,
        Some(&unavailable),
        TermMode::Literal,
        std::slice::from_ref(&term),
        Some(&authority),
        meter,
    );
    if same_hits(&outcome, &expected_hits) && meter.unavailable_dictionary > before {
        unavailable_dictionary_fallbacks = 1;
        meter.control_unavailable_dictionary =
            meter.control_unavailable_dictionary.saturating_add(1);
    }
    let before = meter.missing_authority;
    let missing = query(
        docs,
        visible,
        Some(&unavailable),
        TermMode::Literal,
        std::slice::from_ref(&term),
        None,
        meter,
    );
    if matches!(missing, Outcome::Unavailable("missing authority"))
        && meter.missing_authority > before
    {
        missing_authority_unavailable = true;
        meter.control_missing_authority = meter.control_missing_authority.saturating_add(1);
    }
    let before = meter.missing_coverage;
    let outcome = query(
        docs,
        visible,
        None,
        TermMode::Literal,
        std::slice::from_ref(&term),
        Some(&authority),
        meter,
    );
    let missing_coverage_fallback =
        same_hits(&outcome, &expected_hits) && meter.missing_coverage > before;

    json!({
        "missing_posting_detected": missing_posting_detected,
        "corrupted_coverage_detected": corrupted_coverage_detected,
        "lost_coverage_detected": lost_coverage_detected,
        "without_fallback_mismatches": without_fallback_mismatches,
        "stale_suffix_matched": stale_suffix_matched,
        "stale_suffix_without_scan_mismatches": stale_suffix_without_scan_mismatches,
        "withheld_representatives": withheld_refusals,
        "withheld_bytes_not_read": withheld_bytes,
        "denied_representatives": denied_refusals,
        "denied_bytes_not_read": denied_bytes,
        "unavailable_dictionary_fallbacks": unavailable_dictionary_fallbacks,
        "missing_authority_unavailable": missing_authority_unavailable,
        "missing_coverage_fallback": missing_coverage_fallback,
    })
}
