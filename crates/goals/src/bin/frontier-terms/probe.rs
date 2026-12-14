//! Bounded query comparison: independent scan against literal and borrowed indexes.

use crate::control;
use crate::corpus::{self, ViewCorpus, rank};
use crate::evidence::{cut_evidence, log_stats};
use crate::index::{ENTRY_BYTES, POSTING_BYTES};
use crate::model::{History, VersionId};
use crate::query::{
    LAST, MAX_TERMS_PER_VIEW, Reads, borrow_path, ids, literal_path, terms_for, views,
};
use crate::report::{find, index_value, view_value};
use crate::witness;
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub struct PlanFacts {
    pub schema: String,
    pub task: String,
    pub failure_family: String,
    pub payload_bps: u64,
    pub posting_bytes: u64,
    pub term_bytes: u64,
    pub index_bytes_ns: u64,
    pub workload_bytes: u64,
    pub workload_versions: u64,
    pub workload_postings: u64,
    pub workload_vocabulary: u64,
    pub workload_literal_bytes: u64,
}

struct QueryOutcome {
    view: &'static str,
    terms: Vec<String>,
    oracle: Vec<String>,
    literal: Vec<String>,
    borrow: Vec<String>,
}

pub fn run(
    history: &History,
    plan: &PlanFacts,
    plan_sha256: &str,
    history_sha256: &str,
) -> Result<Value, String> {
    let stats = log_stats(history).map_err(|error| error.to_string())?;
    let mut mismatch = Vec::new();
    if u64::try_from(stats.versions).ok() != Some(plan.workload_versions) {
        mismatch.push("versions");
    }
    if stats.term_doc_pairs != plan.workload_postings {
        mismatch.push("postings");
    }
    if stats.distinct_terms != plan.workload_vocabulary {
        mismatch.push("vocabulary");
    }
    if stats.literal_bytes != plan.workload_literal_bytes {
        mismatch.push("literal_bytes");
    }
    if stats.text_bytes != plan.workload_bytes {
        mismatch.push("document_bytes");
    }
    if plan.posting_bytes != POSTING_BYTES {
        mismatch.push("posting_bytes");
    }
    if plan.term_bytes != ENTRY_BYTES {
        mismatch.push("term_entry_bytes");
    }
    if !mismatch.is_empty() {
        return Err(format!(
            "plan workload does not match the generated log: {}",
            mismatch.join(", ")
        ));
    }
    let cuts = cut_evidence(history);
    let root = crate::index::build(history, 0, LAST)?;
    let east = crate::index::build(history, 1, LAST)?;
    let west = crate::index::build(history, 2, LAST)?;
    let verified = [
        crate::recheck::Verified::certify(history, 0, &root)?,
        crate::recheck::Verified::certify(history, 1, &east)?,
        crate::recheck::Verified::certify(history, 2, &west)?,
    ];
    let mut recheck = crate::recheck::Cost::default();
    let mut corpora: Vec<(&'static str, ViewCorpus)> = Vec::new();
    for view in views() {
        let corpus = corpus::materialize(history, &view)?;
        corpora.push((view.name, corpus));
    }
    let mut outcomes = Vec::new();
    let mut totals = Reads::default();
    let mut literal_mismatches = 0usize;
    let mut borrow_mismatches = 0usize;
    let mut oracle_hits = 0usize;
    let mut fallbacks = 0usize;
    let mut prevented = 0usize;
    let mut proved = 0usize;
    for (_, corpus) in &corpora {
        let set = match corpus.branch {
            0 => &root,
            1 => &east,
            _ => &west,
        };
        let terms = terms_for(corpus);
        let mut queries: Vec<Vec<String>> = terms.iter().map(|term| vec![term.clone()]).collect();
        queries.push(vec!["red".to_string(), "branch".to_string()]);
        queries.push(vec!["red".to_string(), "key".to_string()]);
        for query in queries {
            let oracle = corpus::rank(corpus, &query);
            let covered = crate::recheck::lookup(
                Some(&verified[usize::from(corpus.branch)]),
                corpus,
                &query,
                &mut recheck,
            );
            if covered != oracle {
                return Err("candidate verification changed the ranking".into());
            }
            let (literal, literal_reads) = literal_path(set, corpus, &query);
            let (borrow, borrow_reads, terms_fallback, terms_prevented, terms_proved) =
                borrow_path(set, corpus, &query);
            if literal != oracle {
                literal_mismatches += 1;
            }
            if borrow != oracle {
                borrow_mismatches += 1;
            }
            let mut reads = literal_reads;
            reads.merge(&borrow_reads);
            reads.metadata += corpus.metadata_bytes();
            totals.merge(&reads);
            fallbacks += terms_fallback;
            prevented += terms_prevented;
            proved += terms_proved;
            oracle_hits += oracle.len();
            outcomes.push(QueryOutcome {
                view: corpus.name,
                terms: query,
                oracle: ids(&oracle),
                literal: ids(&literal),
                borrow: ids(&borrow),
            });
        }
    }
    let term_queries: usize = outcomes.iter().map(|outcome| outcome.terms.len()).sum();
    let conjunction_queries = outcomes
        .iter()
        .filter(|outcome| outcome.terms.len() > 1)
        .count();
    let mut witnesses = Vec::new();
    let root_head = find(&corpora, "root-head-latest");
    let east_head = find(&corpora, "east-head");
    let west_head = find(&corpora, "west-head");
    let challenges = verified
        .iter()
        .zip([root_head, east_head, west_head])
        .map(|(scope, view)| scope.challenge(history, view))
        .collect::<Result<Vec<_>, _>>()?;
    if recheck.fallbacks != fallbacks as u64
        || recheck.scan_bytes != totals.fallback
        || recheck.verification_pages != totals.verify_pages
        || recheck.confirmed_nonempty != prevented as u64
    {
        return Err("changed fallback comparison".into());
    }
    let terms = terms_for(root_head);
    if let Some(value) = witness::fingerprint_collision(&root, root_head, &terms) {
        witnesses.push(value);
    }
    if let Some(value) =
        witness::cross_branch_mixing(root_head, &[(1, east_head), (2, west_head)], &terms)
    {
        witnesses.push(value);
    }
    let deny = find(&corpora, "root-deny-410");
    if let Some(value) = witness::revoked_grant(deny, &root, "ninth") {
        witnesses.push(value);
    }
    if let Some(value) = witness::grant_toggle(
        deny,
        find(&corpora, "root-deny-cleared-413"),
        "denied",
        "Deny[9,true] -> Deny[9,false]",
    ) {
        witnesses.push(value);
    }
    let mut blocked = views()
        .into_iter()
        .find(|v| v.name == "east-regranted-412")
        .ok_or("missing branch regrant")?;
    blocked.scope = corpus::GrantScope::Reenact(411);
    let refused = corpus::materialize(history, &blocked)
        .err()
        .ok_or("served a blocked branch")?;
    if refused != "blocked branch" || find(&corpora, "east-regranted-412").docs.is_empty() {
        return Err("incorrect branch authorization".into());
    }
    witnesses.push(
        json!({"kind":"branch_block","branch":1,"policy":411,"refusal":refused,"reopened":412}),
    );
    if let Some(value) = witness::erased_fence(root_head, &root, "temporary") {
        witnesses.push(value);
    }
    if let Some(value) =
        witness::withdrawn_representative(find(&corpora, "root-recorded-21"), &root, "berry")
    {
        witnesses.push(value);
    }
    if let Some(value) =
        witness::stale_statistics(find(&corpora, "root-recorded-24"), root_head, "red")
    {
        witnesses.push(value);
    }
    if let Some(value) = witness::nonmatching_update(
        find(&corpora, "root-recorded-22"),
        find(&corpora, "root-recorded-23"),
        "red",
    ) {
        witnesses.push(value);
    }
    let recorded = rank(root_head, &["red".to_string()]);
    let effective = rank(find(&corpora, "root-head-effective"), &["red".to_string()]);
    let cut_split = ids(&recorded) != ids(&effective);
    if cut_split {
        witnesses.push(json!({
            "kind": "recorded_effective_cut_split",
            "term": "red",
            "recorded_cut": LAST,
            "effective_time": 20,
            "recorded_hits": ids(&recorded),
            "effective_hits": ids(&effective),
            "shortcut_ignores_event_bound": true,
        }));
    }
    witnesses.push(control::synthetic_false_absence());
    witnesses.push(control::synthetic_statistics_reversal());
    let private_scope_isolated = corpora.iter().all(|(_, corpus)| {
        corpus
            .docs
            .iter()
            .all(|doc| doc.id.branch == 0 || doc.id.branch == corpus.branch)
    });
    let erasure_everywhere = corpora
        .iter()
        .all(|(_, corpus)| corpus.grant.erased.contains(&31));

    if literal_mismatches != 0
        || borrow_mismatches != 0
        || !private_scope_isolated
        || !erasure_everywhere
        || !cut_split
    {
        return Err("rank, coverage or authorization mismatch".into());
    }
    let mut outcome_json = Vec::new();
    for outcome in &outcomes {
        outcome_json.push(json!([
            outcome.view,
            outcome.terms,
            outcome.oracle,
            outcome.literal,
            outcome.borrow,
        ]));
    }
    let digest = sha256_hex(
        serde_json::to_string(&outcome_json)
            .map_err(|error| error.to_string())?
            .as_bytes(),
    );
    let actors: Vec<Value> = stats
        .actors
        .iter()
        .map(|(actor, versions)| json!({"actor": actor, "versions": versions}))
        .collect();
    let cut_epochs: Vec<u64> = history
        .long_log()
        .iter()
        .map(|transaction| transaction.cut.epoch)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let cut_checkpoints: Vec<u64> = history
        .long_log()
        .iter()
        .map(|transaction| transaction.cut.checkpoint)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let commitments: Vec<&str> = history
        .long_log()
        .iter()
        .map(|transaction| transaction.cut.commitment.as_str())
        .collect();
    let commitment_digest = sha256_hex(commitments.join("|").as_bytes());
    let corpus_values: Vec<Value> = corpora
        .iter()
        .map(|(_, corpus)| view_value(corpus))
        .collect();
    let plan_match = json!({
        "transactions": stats.transactions as u64 == 384,
        "versions": stats.versions as u64 == 1536,
        "postings": stats.term_doc_pairs == 9214,
        "vocabulary": stats.distinct_terms == 1839,
        "literal_bytes": stats.literal_bytes == 650631,
        "document_bytes": stats.text_bytes == 724992,
        "posting_bytes": plan.posting_bytes == POSTING_BYTES,
        "term_entry_bytes": plan.term_bytes == ENTRY_BYTES,
        "plan_versions": u64::try_from(stats.versions).unwrap_or(u64::MAX) == plan.workload_versions,
        "plan_postings": stats.term_doc_pairs == plan.workload_postings,
        "plan_vocabulary": stats.distinct_terms == plan.workload_vocabulary,
        "plan_literal_bytes": stats.literal_bytes == plan.workload_literal_bytes,
        "plan_document_bytes": stats.text_bytes == plan.workload_bytes,
    });
    let report = json!({
        "schema": "qoredb-goals/frontier-terms/v1",
        "plan_sha256": plan_sha256,
        "history_sha256": history_sha256,
        "qualification_evidence": false,
        "plan": {
            "schema": plan.schema,
            "task": plan.task,
            "failure_family": plan.failure_family,
            "payload_bps": plan.payload_bps,
            "posting_bytes": plan.posting_bytes,
            "term_entry_bytes": plan.term_bytes,
            "index_bytes_ns": plan.index_bytes_ns,
            "workload": {
                "bytes": plan.workload_bytes,
                "versions": plan.workload_versions,
                "postings": plan.workload_postings,
                "vocabulary": plan.workload_vocabulary,
                "literal_bytes": plan.workload_literal_bytes,
            },
        },
        "bound": {
            "first_position": crate::model::FIRST_POSITION,
            "last_position": LAST,
            "transactions": stats.transactions,
            "versions": stats.versions,
            "file_positions": history.max_position,
            "tail_transactions_outside_bound": history.tail_transactions().len(),
        },
        "log": {
            "transactions": stats.transactions,
            "versions": stats.versions,
            "text_bytes": stats.text_bytes,
            "tokens": stats.tokens,
            "repeat_tokens": stats.tokens.saturating_sub(stats.term_doc_pairs),
            "term_doc_pairs": stats.term_doc_pairs,
            "distinct_terms": stats.distinct_terms,
            "literal_bytes": stats.literal_bytes,
            "duplicate_documents": stats.duplicate_documents,
            "branches": 1 + history.forks.len(),
            "forks": history.forks.len(),
            "policies": history.policies.len(),
            "policy_tip": history.policy_tip,
            "version_policies": stats.version_policies.iter().copied().collect::<Vec<_>>(),
            "actors": actors,
            "plan_workload_match": plan_match,
        },
        "cuts": {
            "recorded_cuts": cuts.recorded_cuts,
            "recorded_tie_groups": cuts.tie_groups,
            "max_recorded_tie_width": cuts.max_width,
            "recorded_epochs": cut_epochs,
            "recorded_checkpoints": cut_checkpoints,
            "recorded_commitment_digest": commitment_digest,
            "recorded_tie_example": cuts.example.as_ref().map(|(through, positions)| json!({
                "through": through, "positions": positions,
            })),
            "effective_time_tie_groups": cuts.time_tie_groups,
            "effective_time_tie_versions": cuts.time_tie_versions,
            "max_effective_time_tie_width": cuts.max_time_width,
            "effective_time_tie_example": cuts.time_example.as_ref().map(|tie| json!({
                "key": tie.key, "time": tie.time,
                "versions": tie.versions.iter().map(VersionId::key).collect::<Vec<_>>(),
            })),
        },
        "representations": {
            "root": index_value(&root),
            "east": index_value(&east),
            "west": index_value(&west),
            "literal_vs_borrow": {
                "root_literal_bytes": root.stats.literal_index_bytes(),
                "root_borrow_bytes": root.stats.borrow_index_bytes(),
                "saved_bytes": root.stats.saved_dictionary_bytes(),
                "borrow_requires_byte_verification": true,
                "no_shared_dictionary_across_scopes": true,
            },
        },
        "views": corpus_values,
        "queries": {
            "checked": outcomes.len(),
            "term_queries": term_queries,
            "conjunction_queries": conjunction_queries,
            "views": corpora.len(),
            "terms_per_view_limit": MAX_TERMS_PER_VIEW,
            "oracle_hits": oracle_hits,
            "literal_mismatches": literal_mismatches,
            "borrow_mismatches": borrow_mismatches,
            "borrow_fallbacks": fallbacks,
            "false_absences_prevented_by_fallback": prevented,
            "absences_proven_by_authorized_scan": proved,
            "outcome_digest": digest,
        },
        "witnesses": witnesses,
        "candidate_union":recheck,
        "coverage_failures":challenges,
        "transcripts":outcome_json,
        "checks": {
            "all_queries_agree": literal_mismatches == 0 && borrow_mismatches == 0,
            "oracle_equals_literal": literal_mismatches == 0,
            "oracle_equals_borrow": borrow_mismatches == 0,
            "verified_or_scanned": totals.verify_pages>0 && fallbacks==prevented+proved,
            "false_absence_emitted": literal_mismatches != 0 || borrow_mismatches != 0,
            "private_scope_isolated": private_scope_isolated,
            "recorded_and_effective_cuts_distinct": cut_split,
            "erasure_fence_applies_to_old_pins": erasure_everywhere,
            "grant_transitions_observed": history.policies.len(),
        },
        "bills": totals.value(),
        "caveats": [
            "Plan literal bytes cover all 1536 versions across three scopes; per-scope dictionaries are smaller.",
            "All records share one generated domain; cross-domain mixing is inapplicable, not tested.",
            "Current grants fence historical cuts. Transition cases reenact the grant at that step, with the final erasure fence.",
            "Borrow bills one 4160-byte page per successful representative read; collisions are structural, not measured.",
            "Generated Span long log only; not a production workload or a qualification.",
            "In-memory correctness falsifier; no storage engine, no timing benchmark, no measured I/O.",
            "The 8-bit fingerprint width is deliberately narrow; ledger entry bytes are modeled at 16.",
            "Policies 410-414 are outside the 384-transaction log bound but define the grant timeline.",
            "Tail transactions 409/415/416 are recorded by the file and excluded from the log.",
            "Corpora collapse accumulated versions to one live version per key per view.",
            "Fallback bills use the 4160/4096 guard factor on sequential body bytes, not observed reads.",
            "Synthetic controls are labelled and are not evidence about the real history.",
            "No compression, audit sharing or physical purge is modeled; no PB claim follows.",
        ],
    });
    Ok(report)
}
