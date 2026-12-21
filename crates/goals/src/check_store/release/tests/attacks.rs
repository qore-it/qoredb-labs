use serde_json::{Value, json};

use super::{CANDIDATE_BYTES, candidate_sha, raw_of, summary, summary_of, valid_report};

fn rejected(value: &Value) {
    assert!(
        summary_of(value).is_err(),
        "forged report was accepted: {}",
        serde_json::to_string(value).unwrap()
    );
}

#[test]
fn rejects_bad_candidate_digest_or_size() {
    let raw = raw_of(&valid_report());
    assert!(summary(&"b".repeat(64), CANDIDATE_BYTES, &raw).is_err());
    assert!(summary(&candidate_sha(), CANDIDATE_BYTES + 1, &raw).is_err());
    assert!(summary(&candidate_sha().to_uppercase(), CANDIDATE_BYTES, &raw).is_err());
    assert!(summary(&"a".repeat(63), CANDIDATE_BYTES, &raw).is_err());
    assert!(summary(&candidate_sha(), 0, &raw).is_err());
}

#[test]
fn rejects_older_schema_wrong_tool_and_bad_qualification() {
    let mut old = valid_report();
    old["schema"] = json!("qoredb-goals/check-store-report/v23");
    rejected(&old);

    let mut future = valid_report();
    future["schema"] = json!("qoredb-goals/check-store-report/v25");
    rejected(&future);

    let mut tool = valid_report();
    tool["tool"] = json!("qoredb-goals screen");
    rejected(&tool);

    let mut qualified = valid_report();
    qualified["qualification"]["status"] = json!("qualified");
    rejected(&qualified);

    let mut reason = valid_report();
    reason["qualification"]["reason"] = json!("multi-PB qualified");
    rejected(&reason);

    let mut status = valid_report();
    status["status"] = json!("incomplete");
    rejected(&status);
}

#[test]
fn rejects_plan_and_candidate_artifact_mismatches() {
    let mut path = valid_report();
    path["plan"]["path"] = json!("/trusted/check-store.json");
    rejected(&path);

    let mut sha = valid_report();
    sha["plan"]["sha256"] = json!("b".repeat(64));
    rejected(&sha);

    let mut bytes = valid_report();
    bytes["plan"]["bytes"] = json!(3_402);
    rejected(&bytes);

    let mut binary_sha = valid_report();
    binary_sha["binary"]["sha256"] = json!("b".repeat(64));
    rejected(&binary_sha);

    let mut binary_bytes = valid_report();
    binary_bytes["binary"]["bytes"] = json!(CANDIDATE_BYTES + 1);
    rejected(&binary_bytes);
}

#[test]
fn rejects_missing_unknown_duplicate_and_bad_status_checks() {
    let mut missing = valid_report();
    missing["checks"].as_array_mut().unwrap().pop();
    missing["counts"]["total"] = json!(230);
    missing["counts"]["passed"] = json!(230);
    rejected(&missing);

    let mut duplicate = valid_report();
    let first = duplicate["checks"][0].clone();
    duplicate["checks"].as_array_mut().unwrap().push(first);
    duplicate["counts"]["total"] = json!(232);
    duplicate["counts"]["passed"] = json!(232);
    rejected(&duplicate);

    let mut unknown = valid_report();
    let last = unknown["checks"].as_array_mut().unwrap().len() - 1;
    unknown["checks"][last]["id"] = json!("invented.check");
    rejected(&unknown);

    let mut bad_status = valid_report();
    bad_status["checks"][0]["status"] = json!("skip");
    rejected(&bad_status);

    let mut unknown_field = valid_report();
    unknown_field["checks"][0]["accepted"] = json!(true);
    rejected(&unknown_field);

    let mut missing_field = valid_report();
    missing_field.as_object_mut().unwrap().remove("measured");
    rejected(&missing_field);

    let mut extra_top = valid_report();
    extra_top["qualification_evidence"] = json!(true);
    rejected(&extra_top);

    let mut wrong_type = valid_report();
    wrong_type["counts"]["passed"] = json!("231");
    rejected(&wrong_type);

    let mut oversized = raw_of(&valid_report());
    oversized.resize(4 * 1024 * 1024 + 1, b' ');
    assert!(summary(&candidate_sha(), CANDIDATE_BYTES, &oversized).is_err());
}

#[test]
fn rejects_inconsistent_counters_and_status_contradictions() {
    let mut counter = valid_report();
    counter["counts"]["passed"] = json!(230);
    rejected(&counter);

    let mut total = valid_report();
    total["counts"]["total"] = json!(230);
    rejected(&total);

    let mut positive_failed = valid_report();
    positive_failed["counts"]["passed"] = json!(230);
    positive_failed["counts"]["failed"] = json!(1);
    positive_failed["checks"][0]["status"] = json!("fail");
    rejected(&positive_failed);

    let mut positive_failure_log = valid_report();
    positive_failure_log["failures"] = json!(["point.reads: mismatch"]);
    rejected(&positive_failure_log);

    let mut negative_clean = valid_report();
    negative_clean["status"] = json!("failed");
    rejected(&negative_clean);
}

#[test]
fn rejects_evidence_that_disagrees_with_passed_checks() {
    let mut tier = valid_report();
    tier["tier"]["parked_locator_bytes"] = json!(0);
    rejected(&tier);

    let mut missing = valid_report();
    missing["partition"] = Value::Null;
    rejected(&missing);

    let mut reflink = valid_report();
    reflink["reflink"] = Value::Null;
    rejected(&reflink);

    let mut unknown = valid_report();
    unknown["compact"]["invented"] = json!(1);
    rejected(&unknown);
}

#[test]
fn rejects_coverage_and_query_evidence_not_bound_to_the_builtin_plan() {
    for key in ["transactions", "deliveries", "ranges"] {
        let mut truncated = valid_report();
        truncated[key].as_array_mut().unwrap().pop();
        rejected(&truncated);
    }
    let mut mislabeled = valid_report();
    mislabeled["queries"][0]["label"] = json!("absent-zebra");
    rejected(&mislabeled);
    let mut no_restore = valid_report();
    no_restore["queries"][0]["restored_match"] = json!(false);
    rejected(&no_restore);
    let mut coverage = valid_report();
    coverage["coverage"]["documents"] = json!(15);
    rejected(&coverage);

    let mut queries_coverage = valid_report();
    queries_coverage["queries"].as_array_mut().unwrap().pop();
    rejected(&queries_coverage);

    let mut wrong_count = valid_report();
    wrong_count["coverage"]["queries"] = json!(17);
    rejected(&wrong_count);

    let mut oracle = valid_report();
    oracle["queries"][0]["oracle_match"] = json!(false);
    rejected(&oracle);

    let mut paired_path = valid_report();
    paired_path["queries"][0]["automatic"]["path"] = json!("scan");
    rejected(&paired_path);

    let mut paired_oracle = valid_report();
    paired_oracle["queries"][0]["scan"]["matches_oracle"] = json!(false);
    rejected(&paired_oracle);

    let mut ranges = valid_report();
    ranges["ranges"][0]["pages"] = json!(0);
    rejected(&ranges);
}

#[test]
fn rejects_advertised_backup_restore_evidence_and_inflated_payloads() {
    let mut missing_evidence = valid_report();
    missing_evidence["measured"]["backup_physical_bytes"] = Value::Null;
    rejected(&missing_evidence);

    let mut unequal = valid_report();
    unequal["measured"]["backup_physical_bytes"] = json!(159_745);
    rejected(&unequal);

    let mut zero = valid_report();
    zero["measured"]["backup_physical_bytes"] = json!(0);
    rejected(&zero);

    let mut failed_restore = valid_report();
    failed_restore["status"] = json!("failed");
    failed_restore["counts"]["passed"] = json!(230);
    failed_restore["counts"]["failed"] = json!(1);
    for check in failed_restore["checks"].as_array_mut().unwrap() {
        if check["id"] == json!("restore") {
            check["status"] = json!("fail");
        }
    }
    failed_restore["failures"] = json!(["restore: mismatched restored bytes"]);
    rejected(&failed_restore);

    let mut payload = valid_report();
    payload["measured"]["store_logical_bytes"] = json!(400);
    rejected(&payload);

    let mut tb = valid_report();
    tb["measured"]["store_logical_bytes"] = json!(2_000_000_000_000_000u64);
    tb["branch_inventory"]["logical_payload_bytes"] = json!(2_000_000_000_000_000u64);
    rejected(&tb);

    let mut zero_smoke = valid_report();
    zero_smoke["measured"]["store_logical_bytes"] = json!(0);
    zero_smoke["branch_inventory"]["logical_payload_bytes"] = json!(0);
    rejected(&zero_smoke);

    let mut branch_missing = valid_report();
    branch_missing["branch_inventory"] = Value::Null;
    rejected(&branch_missing);

    let mut branch_frames = valid_report();
    branch_frames["branch_inventory"]["stored_frame_bytes"] = json!(9_555);
    rejected(&branch_frames);

    let mut branch_unknown = valid_report();
    branch_unknown["branch_inventory"]["extra"] = json!(1);
    rejected(&branch_unknown);
}

#[test]
fn rejects_duplicate_top_level_keys() {
    let raw = String::from_utf8(raw_of(&valid_report())).unwrap();
    let target = format!(
        "\"schema\":\"{}\"",
        crate::check_store::report::REPORT_SCHEMA
    );
    assert!(raw.contains(&target));
    let duplicated = raw.replacen(&target, &format!("{target},{target}"), 1);
    assert!(summary(&candidate_sha(), CANDIDATE_BYTES, duplicated.as_bytes()).is_err());
}

#[test]
fn empty_or_malformed_json_is_rejected() {
    assert!(summary(&candidate_sha(), CANDIDATE_BYTES, b"").is_err());
    assert!(summary(&candidate_sha(), CANDIDATE_BYTES, b"[]").is_err());
    assert!(summary(&candidate_sha(), CANDIDATE_BYTES, b"{").is_err());
    let mut not_json = raw_of(&valid_report());
    not_json.push(b'x');
    assert!(summary(&candidate_sha(), CANDIDATE_BYTES, &not_json).is_err());
}
