use qoredb_goals::GoalError;
use serde_json::{Value, json};

use super::guard::QUALIFICATION_REASON;
use super::summary;
use crate::check_store::{plan, progress, report};

mod attacks;

pub(super) const CANDIDATE_BYTES: u64 = 12_345;

pub(super) fn candidate_sha() -> String {
    "a".repeat(64)
}

pub(super) fn raw_of(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

pub(super) fn summary_of(value: &Value) -> Result<Value, GoalError> {
    summary(&candidate_sha(), CANDIDATE_BYTES, &raw_of(value))
}

fn coverage() -> report::Coverage {
    let builtin = plan::parse(plan::BUILTIN).unwrap();
    super::expected_coverage(&builtin)
}

pub(super) fn valid_report() -> Value {
    let ids = progress::inventory(report::REPORT_SCHEMA).unwrap();
    let plan_sha = qoredb_goals::canonical::sha256_hex(plan::BUILTIN);
    let plan_bytes = plan::BUILTIN.len() as u64;
    let checks: Vec<Value> = ids
        .iter()
        .map(|id| {
            json!({
                "id": id,
                "group": "test",
                "status": "pass",
                "detail": format!("verified {id}"),
            })
        })
        .collect();
    let mut queries = vec![json!({
        "label": "red-latest",
        "index_vs_scan": true,
        "automatic": {"path": "index", "matches_oracle": true, "decoded_bytes": 100},
        "scan": {"path": "scan", "matches_oracle": true, "decoded_bytes": 900},
        "oracle_match": true,
    })];
    for query in plan::fixture().queries.into_iter().skip(1) {
        queries.push(json!({
            "label": query.label,
            "automatic": {"path": "scan", "matches_oracle": true, "decoded_bytes": 900},
            "index_vs_scan": null,
            "oracle_match": true,
        }));
    }
    for q in &mut queries {
        q["restored_match"] = json!(true);
        q["restored"] = q["automatic"].clone();
    }
    let mut report = json!({
        "schema": report::REPORT_SCHEMA,
        "tool": super::guard::TOOL,
        "status": "passed",
        "qualification": {"status": "none", "reason": QUALIFICATION_REASON},
        "binary": {
            "path": "/trusted/local/qoredb",
            "sha256": candidate_sha(),
            "bytes": CANDIDATE_BYTES,
        },
        "plan": {
            "path": "built-in",
            "sha256": plan_sha,
            "bytes": plan_bytes,
        },
        "work": "/fresh/work",
        "counts": {
            "total": ids.len(),
            "passed": ids.len(),
            "failed": 0,
            "unchecked": 0,
        },
        "checks": checks,
        "queries": queries,
        "transactions": [],
        "deliveries": [],
        "ranges": [{
            "branch": "main",
            "cut": 1,
            "selector": "all",
            "filters": [],
            "row_limit": 2,
            "examined_limit": 2,
            "restored": true,
            "pages": 3,
            "empty_pages": 1,
            "items": 4,
            "examined": 5,
            "decoded_bytes": 900,
            "skipped": 2,
            "verified_versions": 0,
            "elapsed_ms": 15,
        }],
        "coverage": serde_json::to_value(coverage()).unwrap(),
        "measured": {
            "command_count": 1195,
            "measured_ms_total": 456,
            "measured_ms_max": 40,
            "wall_ms": 700,
            "store_logical_bytes": 399,
            "store_physical_bytes": 159_744,
            "stored_frame_bytes": 9_554,
            "prefix_before_index_bytes": 1_056_768,
            "prefix_after_index_bytes": 1_056_768,
            "backup_physical_bytes": 159_744,
        },
        "failures": [],
        "limitations": [
            "Answers are replayed from the generated plan, not copied from the binary.",
            "The binary path is operator-supplied and local.",
        ],
    });
    report["group_publication"] = json!({
        "requests": 8, "positions": 8, "durable_commits": 3, "shared_commits": 2,
        "shared_positions": 7, "group_size": 8, "largest_group": 4,
        "isolated_batches": 0, "replays": 0, "failed": 0, "rejected": 0
    });
    let batch = |n: u64| {
        json!({
            "transactions": n, "batches": n / 2, "decoded_bytes": n * 800,
            "max_batch_bytes": 1600, "max_batch_transactions": 2,
            "prepare_us": 10, "writer_us": 60, "max_writer_us": 60
        })
    };
    report["maintenance"] = json!({
        "built_through": 26, "trigger_scans": 3, "selective_scan_bytes": 75000,
        "before_kill": batch(2), "resumed": batch(24), "eager": batch(26),
        "scan_bytes": 24000, "index_bytes": 1000, "caught_up_postings": 90,
        "loaded_file_bytes": 60000, "auto_file_bytes": 80000, "eager_file_bytes": 85000
    });
    report["partition"] = json!(crate::check_store::partition::fixture());
    report["tier"] = json!(crate::check_store::tier::fixture());
    report["tier_read"] = json!(crate::check_store::tier_read::fixture());
    report["tier_cache"] = json!(crate::check_store::tier_cache::fixture());
    report["tier_mirror"] = json!(crate::check_store::tier_mirror::fixture());
    report["tier_pool"] = json!(crate::check_store::tier_pool::fixture());
    report["tier_donors"] = json!(crate::check_store::donors::fixture());
    report["compact"] = json!(crate::check_store::compact::fixture());
    report["tier_code"] = json!(crate::check_store::tier_code::fixture());
    report["packing"] = json!(crate::check_store::packing::fixture());
    report["packing_plan"] = json!(crate::check_store::packing_plan::fixture());
    report["proofs"] = json!(crate::check_store::proofs::fixture());
    report["placement"] = json!(crate::check_store::placement::fixture());
    report["window"] = json!(crate::check_store::window::fixture());
    report["scrub"] = json!(crate::check_store::scrub::fixture());
    report["extent"] = json!(crate::check_store::extent::fixture());
    report["reflink"] = json!(crate::check_store::reflink::fixture(
        crate::check_store::reflink::Capability::Clone
    ));
    report["branch_inventory"] = json!({
        "store_id": [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
        "main_head": 13,
        "named_branches": 3,
        "branch_transactions": 5,
        "branch_decisions": 6,
        "events": 35,
        "logical_payload_bytes": 399,
        "stored_frame_bytes": 9_554,
    });
    let results = [
        "committed",
        "committed",
        "conflict",
        "committed",
        "conflict",
        "read_only",
        "conflict",
    ];
    report["transactions"]=Value::Array(["commit","disjoint","stale","claim","compete","read","atomic"]
        .into_iter().zip(results).map(|(key,status)|json!({"replayed":true,"restored":true,"outcome":{
            "request_id":format!("txn/{key}"),"status":status,"store_id":report["branch_inventory"]["store_id"]}})).collect());
    report["deliveries"] = Value::Array(
        [
            (8, 10, 3),
            (8, 10, 3),
            (10, 11, 1),
            (10, 11, 1),
            (8, 12, 6),
            (10, 11, 1),
            (11, 12, 2),
            (12, 12, 0),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (a, b, n))| {
            json!({"name":if i==4{"invoices"}else{"warehouse"},
            "restored":i>=5,"after":a,"through":b,"events":n,"token_sha256":"b".repeat(64)})
        })
        .collect(),
    );
    let range = report["ranges"][0].clone();
    report["ranges"] = Value::Array(
        (0..86)
            .map(|i| {
                let mut row = range.clone();
                row["restored"] = json!(i >= 82);
                row
            })
            .collect(),
    );
    report
}

#[test]
fn passing_report_returns_the_pinned_contract_summary() {
    let value = valid_report();
    let out = summary_of(&value).unwrap();
    assert_eq!(out["status"], json!("passed"));
    assert_eq!(out["passed"], json!(true));
    assert_eq!(out["checks"], json!(231));
    assert_eq!(out["checks_passed"], json!(231));
    assert_eq!(out["checks_failed"], json!(0));
    assert_eq!(out["checks_unchecked"], json!(0));
    assert_eq!(
        out["plan_sha256"],
        json!(qoredb_goals::canonical::sha256_hex(plan::BUILTIN))
    );
    assert_eq!(out["smoke_payload_bytes"], json!(399));
    assert_eq!(
        out["report_sha256"],
        json!(qoredb_goals::canonical::sha256_hex(&raw_of(&value)))
    );
    assert_eq!(out["candidate_sha256"], json!(candidate_sha()));
    assert_eq!(out["candidate_bytes"], json!(CANDIDATE_BYTES));
    assert_eq!(out["nonqualifying"], json!(true));
    assert_eq!(out["tb_evidence"], json!(false));
    assert_eq!(out["durability_evidence"], json!(false));
    assert_eq!(out["production_evidence"], json!(false));
    assert!(out.get("diagnostics").is_none());
}

#[test]
fn optional_comparison_is_accepted_without_changing_the_verdict() {
    let mut value = valid_report();
    value["comparison"] = json!({
        "previous_report_sha256": "b".repeat(64),
        "previous_binary_sha256": candidate_sha(),
        "previous_passed": 231,
        "previous_total": 231,
        "added": [],
        "fixed": [],
        "newly_verified": [],
        "regressed": [],
        "lost_coverage": [],
    });
    let out = summary_of(&value).unwrap();
    assert_eq!(out["passed"], json!(true));
}

#[test]
fn true_failed_and_incomplete_reports_return_passed_false_with_diagnostics() {
    let mut failed = valid_report();
    failed["status"] = json!("failed");
    failed["counts"]["passed"] = json!(230);
    failed["counts"]["failed"] = json!(1);
    for check in failed["checks"].as_array_mut().unwrap() {
        if check["id"] == json!("point.reads") {
            check["status"] = json!("fail");
        }
    }
    failed["failures"] = json!(["point.reads: 42/43 reads at cut 6"]);
    let out = summary_of(&failed).unwrap();
    assert_eq!(out["status"], json!("failed"));
    assert_eq!(out["passed"], json!(false));
    assert_eq!(out["checks_failed"], json!(1));
    assert_eq!(out["diagnostics"]["failed_checks"], json!(["point.reads"]));
    assert_eq!(
        out["diagnostics"]["failures"],
        json!(["point.reads: 42/43 reads at cut 6"])
    );

    let mut incomplete = valid_report();
    incomplete["status"] = json!("failed");
    incomplete["counts"]["passed"] = json!(230);
    incomplete["counts"]["unchecked"] = json!(1);
    for check in incomplete["checks"].as_array_mut().unwrap() {
        if check["id"] == json!("point.reads") {
            check["status"] = json!("unchecked");
        }
    }
    let out = summary_of(&incomplete).unwrap();
    assert_eq!(out["passed"], json!(false));
    assert_eq!(
        out["diagnostics"]["unchecked_checks"],
        json!(["point.reads"])
    );
}
