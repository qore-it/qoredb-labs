use serde_json::json;

use super::*;
use crate::convergence::research::validate::MAX_SOURCES;

fn fill(text: &str, max: usize) -> String {
    let mut out = String::new();
    while out.len() < max {
        out.push_str(text);
    }
    out.truncate(max);
    out.trim_end().to_string()
}

#[test]
fn sources_are_sorted_and_mechanisms_indexed_with_provenance_and_missing_coverage() {
    let mut b = source("b");
    b.finding =
        "A fencing token and lease epoch preserve commit order with monotonic timestamp and out of order protection."
            .to_string();
    let mut a = source("a");
    a.finding =
        "A log structured history retains a version chain for point in time reads.".to_string();
    let c = source("c");
    let one = report(&intake(vec![b.clone(), a.clone(), c.clone()]), &[]);
    let two = report(&intake(vec![c, a, b]), &[]);
    assert_eq!(sorted_ids(&one), vec!["a", "b", "c"]);
    let mut left = one.clone();
    let mut right = two.clone();
    left["raw_sha256"] = json!("");
    right["raw_sha256"] = json!("");
    assert_eq!(left, right);

    let sources = one["sources"].as_array().expect("sources");
    let a_source = &sources[0];
    assert_eq!(mechanism_names(a_source), vec!["history"]);
    assert_eq!(a_source["mechanism_status"], "matched");
    assert_eq!(a_source["title"], "primary source a");
    assert_eq!(a_source["url"], "https://example.com/a");
    assert_eq!(a_source["section"], "reviewed notes");
    assert_eq!(a_source["reviewed"], "2026-12-18");
    assert_eq!(
        a_source["finding"],
        "A log structured history retains a version chain for point in time reads."
    );
    assert_eq!(a_source["limit"], "differs from the local workload");
    assert_eq!(a_source["test"], "a local counterexample refutes it");
    assert_eq!(a_source["source_digest"].as_str().unwrap().len(), 64);

    let matches = a_source["matches"].as_array().expect("matches");
    assert!(!matches.is_empty());
    for hit in matches {
        assert_eq!(hit["mechanism"], "history");
        assert!(["phrase", "keyword"].contains(&hit["kind"].as_str().unwrap()));
        assert!(!hit["snippet"].as_str().unwrap().is_empty());
    }
    let vocabulary = all_vocabulary();
    for item in sources {
        for mechanism in mechanism_names(item) {
            assert!(vocabulary.contains(&mechanism.as_str()));
        }
    }
    assert_eq!(mechanism_names(&sources[1]), vec!["ordering", "fencing"]);
    assert!(mechanism_names(&sources[2]).is_empty());
    assert_eq!(sources[2]["mechanism_status"], "no_mechanism");
    assert!(sources[2]["matches"].as_array().unwrap().is_empty());
    assert_eq!(one["unmechanized_source_ids"], json!(["c"]));

    let missing: Vec<String> = one["missing_coverage"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        missing,
        vec![
            "cells",
            "disaggregation",
            "indexing",
            "repair",
            "automation"
        ]
    );
    assert_eq!(one["coverage"].as_array().unwrap().len(), 8);
    let groups = one["by_mechanism"].as_array().unwrap();
    assert_eq!(groups.len(), 8);
    let history_group = &groups[4];
    assert_eq!(history_group["mechanism"], "history");
    assert_eq!(history_group["covered"], true);
    assert_eq!(history_group["source_ids"], json!(["a"]));
    assert!(!history_group["matches"].as_array().unwrap().is_empty());
    assert_eq!(groups[0]["covered"], true);
    assert_eq!(groups[1]["covered"], false);

    assert_eq!(one["schema"], "qoredb-goals/research-index/v1");
    assert_eq!(one["task"], TASK);
    assert_eq!(one["non_promoting"], true);
    assert_eq!(one["promotion_authorized"], false);
    assert_eq!(one["vocabulary"], serde_json::to_value(VOCAB).unwrap());
    assert_eq!(one["raw_sha256"].as_str().unwrap().len(), 64);
    assert_eq!(one["sources_digest"].as_str().unwrap().len(), 64);
    assert_eq!(one["history_digest"].as_str().unwrap().len(), 64);
}

#[test]
fn history_states_and_earlier_counts_are_distinct_and_digest_bound() {
    let mut source_a = source("a");
    source_a.finding = "ordering via a sequencer".to_string();
    let raw = intake(vec![source_a]);
    let empty = report(&raw, &[]);
    assert_eq!(empty["history"]["state"], "no_prior");
    assert_eq!(empty["history"]["no_prior"], true);
    assert_eq!(empty["history"]["no_mechanism"], false);
    assert_eq!(empty["history"]["ranked_count"], 0);
    assert_eq!(empty["history"]["earlier_count"], 0);
    assert_eq!(
        empty["history"]["decision_digest"].as_str().unwrap().len(),
        64
    );

    let neutral = [design(
        TASK,
        "plain",
        1,
        "r1",
        "neutral observation",
        "reopen later",
        Disposition::Equivalent,
    )];
    let no_mechanism = report(&raw, &neutral);
    assert_eq!(no_mechanism["history"]["state"], "no_mechanism");
    assert_eq!(no_mechanism["history"]["no_prior"], false);
    assert_eq!(no_mechanism["history"]["no_mechanism"], true);
    assert_eq!(no_mechanism["history"]["ranked_count"], 1);
    assert_eq!(
        no_mechanism["history"]["ranked"][0]["matched_mechanism_count"],
        0
    );

    let first = design(
        TASK,
        "ordering-family",
        1,
        "r1",
        "ordering before sequencer",
        "reopen ordering",
        Disposition::Refine,
    );
    let second = design(
        TASK,
        "ordering-family",
        2,
        "r2",
        "ordering after sequencer",
        "reopen monotonic",
        Disposition::Refine,
    );
    let prior = report(&raw, &[first.clone(), second.clone()]);
    assert_eq!(prior["history"]["state"], "prior");
    assert_eq!(prior["history"]["no_prior"], false);
    assert_eq!(prior["history"]["no_mechanism"], false);
    assert_eq!(prior["history"]["scoped_entries"], 2);
    assert_eq!(prior["history"]["scoped_families"], 1);
    assert_eq!(prior["history"]["earlier_count"], 1);
    assert_eq!(prior["history"]["ranked_count"], 1);
    let ranked = &prior["history"]["ranked"][0];
    assert_eq!(ranked["run_id"], "r2");
    assert_eq!(ranked["sequence"], 2);
    assert_eq!(ranked["earlier_count"], 1);
    assert!(ranked["matched_term_count"].as_u64().unwrap() > 0);

    let decision_before = prior["history"]["decision_digest"].clone();
    let history_before = prior["history_digest"].clone();
    let rank_before = ranked["decision_digest"].clone();
    let mut changed_first = first;
    changed_first.note.finding = "ordering before sequencer changed".to_string();
    let changed = report(&raw, &[changed_first, second]);
    assert_ne!(changed["history"]["decision_digest"], decision_before);
    assert_ne!(changed["history_digest"], history_before);
    assert_eq!(
        changed["history"]["ranked"][0]["decision_digest"],
        rank_before
    );
    assert_eq!(changed["history"]["earlier_count"], 1);
}

#[test]
fn ranking_prefers_actual_overlap_then_deterministic_ties_not_outcomes_or_novelty() {
    let mut source_a = source("a");
    source_a.finding = "ordering and history retention of an ordered log version chain".to_string();
    let raw = intake(vec![source_a]);
    let strong = design(
        TASK,
        "strong",
        1,
        "run-strong",
        "ordered log version chain with history retention ordering",
        "reopen strong",
        Disposition::Blocked,
    );
    let weak = design(
        TASK,
        "weak",
        99,
        "run-weak",
        "ordering only",
        "reopen weak",
        Disposition::Equivalent,
    );
    let tie_b = design(
        TASK,
        "tie-b",
        7,
        "run-tie-b",
        "ordering sequencer ordered",
        "reopen b",
        Disposition::Pivot,
    );
    let tie_a = design(
        TASK,
        "tie-a",
        7,
        "run-tie-a",
        "ordering sequencer ordered",
        "reopen a",
        Disposition::Refine,
    );
    let history = vec![weak.clone(), tie_b.clone(), strong.clone(), tie_a.clone()];
    let one = report(&raw, &history);
    let ranked = one["history"]["ranked"].as_array().unwrap();
    let families: Vec<&str> = ranked
        .iter()
        .map(|entry| entry["family"].as_str().unwrap())
        .collect();
    assert_eq!(families, vec!["strong", "tie-a", "tie-b", "weak"]);
    assert_eq!(
        ranked[0]["matched_mechanisms"],
        json!(["ordering", "history"])
    );
    assert!(
        ranked[0]["matched_term_count"].as_u64().unwrap()
            > ranked[1]["matched_term_count"].as_u64().unwrap()
    );

    let reversed = vec![tie_a.clone(), strong.clone(), tie_b.clone(), weak.clone()];
    assert_eq!(one, report(&raw, &reversed));

    let mut changed_outcome = strong.clone();
    changed_outcome.note.disposition = Disposition::Equivalent;
    let changed = report(&raw, &[weak, tie_b, changed_outcome, tie_a]);
    let changed_ranked = changed["history"]["ranked"].as_array().unwrap();
    let changed_families: Vec<&str> = changed_ranked
        .iter()
        .map(|entry| entry["family"].as_str().unwrap())
        .collect();
    assert_eq!(changed_families, families);
    assert_eq!(
        changed_ranked[0]["matched_term_count"],
        ranked[0]["matched_term_count"]
    );
    assert_eq!(
        changed_ranked[0]["matched_mechanism_count"],
        ranked[0]["matched_mechanism_count"]
    );
}

#[test]
fn no_scope_leakage_and_no_cross_field_phrase_matching() {
    let mut split = source("split");
    split.title = "total".to_string();
    split.section = "order".to_string();
    let raw = intake(vec![split]);
    let solo = report(&raw, &[]);
    assert!(mechanism_names(&solo["sources"][0]).is_empty());

    let foreign = design(
        "qoredb.other",
        "ordering-family",
        1,
        "secret-run",
        "ordering history version chain",
        "reopen ordering",
        Disposition::Pivot,
    );
    let foreign_report = report(&raw, &[foreign]);
    assert_eq!(solo, foreign_report);
    let serialized = serde_json::to_string(&foreign_report).unwrap();
    assert!(!serialized.contains("secret-run"));
    assert!(!serialized.contains("qoredb.other"));
    assert_eq!(foreign_report["history"]["state"], "no_prior");

    let mut prior_art = design(
        TASK,
        "plain",
        1,
        "r1",
        "neutral observation",
        "reopen later",
        Disposition::Equivalent,
    );
    prior_art.note.prior_art = vec!["total".to_string(), "order".to_string()];
    let split_history = report(&raw, &[prior_art]);
    assert_eq!(
        split_history["history"]["ranked"][0]["matched_mechanism_count"],
        0
    );
}

#[test]
fn false_claims_do_not_transfer_and_challenges_bind_falsifiers_and_digests() {
    let mut claim = source("claim");
    claim.finding = "This proves universal safety and is automatically transferable.".to_string();
    claim.limit = "only under one unpublished workload".to_string();
    claim.test = "a held-out counterexample falsifies it".to_string();
    let raw = intake(vec![claim.clone()]);
    let receipt = report(&raw, &[]);
    assert_eq!(receipt["non_promoting"], true);
    assert_eq!(receipt["promotion_authorized"], false);
    let source_out = &receipt["sources"][0];
    assert_eq!(source_out["finding"], claim.finding);
    assert_eq!(source_out["limit"], claim.limit);
    assert_eq!(source_out["test"], claim.test);
    assert_eq!(mechanism_names(source_out), vec!["automation"]);

    let challenge = &receipt["challenges"][0];
    assert_eq!(challenge["source_id"], "claim");
    assert_eq!(challenge["test"], claim.test);
    assert_eq!(challenge["likely_axes"], json!(["automation"]));
    assert_eq!(challenge["evidence_transferable"], false);
    assert_eq!(challenge["non_promoting"], true);
    assert_eq!(challenge["status"], "unverified_local_test_required");
    assert_eq!(challenge["source_digest"], source_out["source_digest"]);
    assert_eq!(challenge["challenge_digest"].as_str().unwrap().len(), 64);
    let conditions = challenge["conditions"].as_array().unwrap();
    assert!(
        conditions
            .iter()
            .any(|value| value.as_str().unwrap().contains(claim.limit.as_str()))
    );
    assert!(conditions.iter().any(|value| {
        value
            .as_str()
            .unwrap()
            .contains("local evidence is required")
    }));

    let mut substring = source("substring");
    substring.finding = "prehistorical museum object".to_string();
    let substring_report = report(&intake(vec![substring]), &[]);
    assert!(mechanism_names(&substring_report["sources"][0]).is_empty());
    assert_eq!(
        substring_report["sources"][0]["mechanism_status"],
        "no_mechanism"
    );

    assert_eq!(index(&raw, &[]).unwrap(), receipt);

    let mut changed_test = claim.clone();
    changed_test.test = "a different counterexample falsifies it".to_string();
    let changed_test_report = report(&intake(vec![changed_test]), &[]);
    assert_eq!(
        changed_test_report["challenges"][0]["test"],
        "a different counterexample falsifies it"
    );
    assert_ne!(
        changed_test_report["challenges"][0]["challenge_digest"],
        challenge["challenge_digest"]
    );
    assert_ne!(
        changed_test_report["sources"][0]["source_digest"],
        source_out["source_digest"]
    );
    assert_ne!(changed_test_report["raw_sha256"], receipt["raw_sha256"]);

    let mut mutations = Vec::new();
    let mut item = claim.clone();
    item.title = "changed title".to_string();
    mutations.push(("title", item));
    let mut item = claim.clone();
    item.url = "https://example.com/changed".to_string();
    mutations.push(("url", item));
    let mut item = claim.clone();
    item.section = "changed section".to_string();
    mutations.push(("section", item));
    let mut item = claim.clone();
    item.reviewed = "2026-12-17".to_string();
    mutations.push(("reviewed", item));
    let mut item = claim.clone();
    item.finding = "universal safety claim changed".to_string();
    mutations.push(("finding", item));
    let mut item = claim.clone();
    item.limit = "only under another workload".to_string();
    mutations.push(("limit", item));
    let mut item = claim.clone();
    item.test = "another counterexample falsifies it".to_string();
    mutations.push(("test", item));
    let mut item = claim.clone();
    item.id = "claim-two".to_string();
    mutations.push(("id", item));
    for (field, item) in mutations {
        let changed = report(&intake(vec![item]), &[]);
        assert_ne!(
            changed["sources"][0]["source_digest"], source_out["source_digest"],
            "{field}"
        );
        assert_ne!(changed["raw_sha256"], receipt["raw_sha256"], "{field}");
    }
}

#[test]
fn maximum_sized_intake_is_bounded_and_permutation_stable() {
    let trigger = "ordering cells disaggregation fencing history indexing repair automation ";
    let mut sources = Vec::new();
    for index in 0..MAX_SOURCES {
        let id = format!("source-{index}");
        let mut item = source(&id);
        item.title = fill(trigger, 160);
        item.section = fill(trigger, 128);
        item.finding = fill(trigger, 384);
        item.limit = fill(trigger, 256);
        item.test = fill(trigger, 256);
        item.url = format!("https://example.com/{id}?{}", "a".repeat(120));
        sources.push(item);
    }
    let one = report(&intake(sources.clone()), &[]);
    assert_eq!(one["sources"].as_array().unwrap().len(), 32);
    assert_eq!(one["missing_coverage"], json!([]));
    assert!(serde_json::to_vec(&one).unwrap().len() <= 512 * 1024);

    let mut reversed = sources;
    reversed.reverse();
    let two = report(&intake(reversed), &[]);
    let mut left = one;
    let mut right = two;
    left["raw_sha256"] = json!("");
    right["raw_sha256"] = json!("");
    assert_eq!(left, right);
}
