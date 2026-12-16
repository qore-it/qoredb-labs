use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tempfile::tempdir;

use super::record;
use super::store::History;
mod code;
mod compact;
mod packing;
mod packing_plan;
mod partition;
mod placement;
mod proofs;
mod support;
mod tier;
mod tier_cache;
mod tier_mirror;
mod tier_pool;
mod tier_read;

fn report(version: u8, statuses: &[(&str, &str)], plan: u8, binary: u8) -> Vec<u8> {
    let ids = ids(version);
    let status = |id: &str| {
        statuses
            .iter()
            .find(|(name, _)| *name == id)
            .map(|(_, status)| *status)
            .unwrap_or("pass")
    };
    let checks: Vec<Value> = ids
        .iter()
        .map(|id| {
            json!({
                "id": id,
                "group": "test",
                "status": status(id),
                "detail": format!("private detail for {id}"),
            })
        })
        .collect();
    let passed = ids.iter().filter(|id| status(id) == "pass").count();
    let failed = ids.iter().filter(|id| status(id) == "fail").count();
    let untested = ids.iter().filter(|id| status(id) == "unchecked").count();
    let queries = json!([
        {
            "label": "pair",
            "index_vs_scan": true,
            "automatic": {"path":"index","matches_oracle":true,"decoded_bytes": 100},
            "scan": {"path":"scan","matches_oracle":true,"decoded_bytes": 900},
        },
        {
            "label": "unpaired",
            "index_vs_scan": null,
            "automatic": {"path":"scan","matches_oracle":true,"decoded_bytes": 5},
        },
    ]);
    let mut report = json!({
        "schema": format!("qoredb-goals/check-store-report/v{version}"),
        "tool": "qoredb-goals check-store",
        "status": if failed == 0 && untested == 0 { "passed" } else { "failed" },
        "qualification": {"status": "none", "reason": "local"},
        "binary": {
            "path": "/abs/private/qoredb",
            "sha256": digest(binary),
            "bytes": 12_345,
        },
        "plan": {
            "path": "/abs/private/check-store.json",
            "sha256": digest(plan),
            "bytes": 6_789,
        },
        "work": "/abs/private/work",
        "counts": {
            "total": ids.len(),
            "passed": passed,
            "failed": failed,
            "unchecked": untested,
        },
        "checks": checks,
        "queries": queries,
        "transactions": [],
        "coverage": {
            "documents": 6,
            "commits": 5,
            "queries": 2,
            "delete_mutations": 2,
            "restore_mutations": 1,
            "empty_documents": 1,
            "multi_version_entities": 2,
            "pinned_cut_queries": 2,
            "event_time_queries": 1,
            "all_queries": 2,
            "late_queries": 2,
        },
        "measured": {
            "command_count": 31,
            "measured_ms_total": 456,
            "measured_ms_max": 40,
            "wall_ms": 700,
            "store_logical_bytes": 1024,
            "store_physical_bytes": 2048,
            "stored_frame_bytes": 512,
            "prefix_before_index_bytes": 128,
            "prefix_after_index_bytes": 256,
            "backup_physical_bytes": 2048,
        },
        "failures": [],
        "limitations": [],
    });
    if version >= 5 {
        report["ranges"] = if failed == 0 && untested == 0 {
            json!([{
                "branch":"main","cut":1,"selector":"all","filters":["--contains=private"],
                "row_limit":2,"examined_limit":2,"pages":3,"empty_pages":1,"items":4,
                "examined":5,"decoded_bytes":900,"skipped":2,"verified_versions":0,
                "elapsed_ms":15,"restored":true
            }])
        } else {
            json!([])
        };
    }
    if version >= 7 && status("ingest.grouped") == "pass" {
        report["group_publication"] = json!({
            "requests":8,"positions":8,"durable_commits":3,"shared_commits":2,"shared_positions":7,
            "group_size":8,"largest_group":4,"isolated_batches":0,"replays":0,"failed":0,"rejected":0
        });
    }
    if version >= 8 && status("audit.auto_recovery") == "pass" {
        let batch = |n: u64| {
            json!({"transactions":n,"batches":n/2,"decoded_bytes":n*800,
            "max_batch_bytes":1600,"max_batch_transactions":2,"prepare_us":10,"writer_us":60,"max_writer_us":60})
        };
        report["maintenance"] = json!({"built_through":26,"trigger_scans":3,"selective_scan_bytes":75000,
            "before_kill":batch(2),"resumed":batch(24),"eager":batch(26),"scan_bytes":24000,"index_bytes":1000,
            "caught_up_postings":90,"loaded_file_bytes":60000,"auto_file_bytes":80000,"eager_file_bytes":85000});
    }
    if version >= 9 && status("partition.audit") == "pass" {
        report["partition"] = json!(crate::check_store::partition::fixture());
    }
    if version >= 10 && status("tier.audit") == "pass" {
        report["tier"] = json!(crate::check_store::tier::fixture());
    }
    if version >= 11 && status("tier.frame_damage") == "pass" {
        report["tier_read"] = json!(crate::check_store::tier_read::fixture());
    }
    if version >= 12 && status("tier.cache_damage") == "pass" {
        report["tier_cache"] = json!(crate::check_store::tier_cache::fixture());
    }
    if version >= 13 && status("tier.mirror_audit") == "pass" {
        report["tier_mirror"] = json!(crate::check_store::tier_mirror::fixture());
    }
    if version >= 14 && status("tier.pool_audit") == "pass" {
        report["tier_pool"] = json!(crate::check_store::tier_pool::fixture());
    }
    if version >= 15 && status("tier.pool_donor_second") == "pass" {
        report["tier_donors"] = json!(crate::check_store::donors::fixture());
    }
    if version >= 15 && status("compact.audit") == "pass" {
        report["compact"] = json!(crate::check_store::compact::fixture());
    }
    if version >= 16 && status("tier.code_audit") == "pass" {
        report["tier_code"] = json!(crate::check_store::tier_code::fixture());
    }
    if version >= 17 && status("packing.audit") == "pass" {
        report["packing"] = json!(crate::check_store::packing::fixture());
    }
    if version >= 18 && status("packing.plan_audit") == "pass" {
        report["packing_plan"] = json!(crate::check_store::packing_plan::fixture());
    }
    if version >= 19 && status("proof.audit") == "pass" {
        report["proofs"] = json!(crate::check_store::proofs::fixture());
    }
    if version >= 20 && status("placement.audit") == "pass" {
        report["placement"] = json!(crate::check_store::placement::fixture());
    }
    report.to_string().into_bytes()
}

use support::{digest, entry_path, ids, load, projection};

#[test]
fn appends_compactly_and_replays_the_same_report_once() {
    let temp = tempdir().unwrap();
    let bytes = report(3, &[], 1, 2);
    record(temp.path(), &bytes).unwrap();
    record(temp.path(), &bytes).unwrap();
    let history = load(temp.path()).unwrap();
    assert_eq!(history.entries.len(), 1);
    assert_eq!(history.entries[0].sequence, 1);
    assert_eq!(history.entries[0].counts.total, 49);
    let paired = history.entries[0].metrics.paired.unwrap();
    assert_eq!(paired.queries, 1);
    assert_eq!(paired.index_decoded_bytes, 100);
    assert_eq!(paired.scan_decoded_bytes, 900);

    let raw = String::from_utf8(std::fs::read(entry_path(temp.path(), 1)).unwrap()).unwrap();
    assert!(!raw.contains("/abs/private"));
    assert!(!raw.contains("private detail"));

    let view = projection(&history);
    assert_eq!(view["entries"], 1);
    assert_eq!(view["latest"]["counts"]["total"], 49);
    assert_eq!(view["observed"]["store_logical_bytes"], 1024);
    assert_eq!(view["observed"]["paired"]["scan_decoded_bytes"], 900);
    assert_eq!(view["goals"][3]["kind"], "uncovered");
    assert_eq!(view["goals"][8]["kind"], "observation");
    assert_eq!(view["timeline"][0]["sequence"], 1);
    super::view::print(&history.entries);
}

#[test]
fn rejects_a_changed_plan_but_accepts_a_new_binary() {
    let temp = tempdir().unwrap();
    record(temp.path(), &report(3, &[], 1, 1)).unwrap();
    assert!(record(temp.path(), &report(3, &[], 7, 1)).is_err());
    assert_eq!(load(temp.path()).unwrap().entries.len(), 1);
    record(temp.path(), &report(3, &[], 1, 9)).unwrap();
    let history = load(temp.path()).unwrap();
    assert_eq!(history.entries.len(), 2);
    assert_eq!(history.entries[1].binary_sha256, digest(9));
}

#[test]
fn separates_added_fixed_and_regressed_checks() {
    let temp = tempdir().unwrap();
    record(temp.path(), &report(2, &[("search.ready", "fail")], 1, 1)).unwrap();
    record(temp.path(), &report(3, &[], 1, 2)).unwrap();
    let upgraded = load(temp.path()).unwrap();
    let view = projection(&upgraded);
    assert_eq!(view["latest"]["counts"]["total"], 49);
    assert_eq!(view["goals"][5]["added"], json!(["range.live"]));
    assert_eq!(view["goals"][7]["added"].as_array().unwrap().len(), 10);
    assert_eq!(view["goals"][6]["fixed"], json!(["search.ready"]));
    assert!(view["goals"][0]["failed"].as_array().unwrap().is_empty());
    drop(upgraded);

    record(temp.path(), &report(3, &[("point.reads", "fail")], 1, 3)).unwrap();
    let regressed = load(temp.path()).unwrap();
    let view = projection(&regressed);
    assert_eq!(view["goals"][4]["failed"], json!(["point.reads"]));
    assert_eq!(view["goals"][4]["regressed"], json!(["point.reads"]));
    assert_eq!(view["goals"][4]["previous"]["passed"], 1);
    assert_eq!(view["latest"]["status"], "failed");
    assert_eq!(view["timeline"].as_array().unwrap().len(), 3);
}

#[test]
fn writable_branch_results_are_added_only_by_version_four() {
    let temp = tempdir().unwrap();
    record(temp.path(), &report(3, &[], 1, 1)).unwrap();
    record(
        temp.path(),
        &report(
            4,
            &[("branch.fork", "fail"), ("branch.restore", "unchecked")],
            1,
            2,
        ),
    )
    .unwrap();
    let old = projection(&load(temp.path()).unwrap());
    let goal = &old["goals"][3];
    assert_eq!(goal["current"]["total"], 9);
    assert_eq!(goal["added"].as_array().unwrap().len(), 9);
    assert_eq!(goal["previous"]["total"], 0);
    assert_eq!(goal["failed"], json!(["branch.fork"]));
    record(temp.path(), &report(4, &[], 1, 3)).unwrap();
    let now = projection(&load(temp.path()).unwrap());
    assert_eq!(now["goals"][3]["current"]["passed"], 9);
    assert_eq!(now["goals"][3]["fixed"], json!(["branch.fork"]));
    assert_eq!(now["goals"][3]["newly_verified"], json!(["branch.restore"]));
}

#[test]
fn version_five_adds_temporal_checks_without_reclassifying_older_results() {
    let dir = tempdir().unwrap();
    assert_eq!(
        (1..=5).map(|v| ids(v).len()).collect::<Vec<_>>(),
        [29, 38, 49, 58, 68]
    );
    record(dir.path(), &report(4, &[], 1, 1)).unwrap();
    record(
        dir.path(),
        &report(
            5,
            &[("range.selectors", "fail"), ("range.restore", "unchecked")],
            1,
            2,
        ),
    )
    .unwrap();
    let first = projection(&load(dir.path()).unwrap());
    let g = &first["goals"][5];
    assert_eq!(g["previous"]["passed"], 3);
    assert_eq!(g["current"]["total"], 13);
    assert_eq!(g["added"].as_array().unwrap().len(), 10);
    assert_eq!(g["regressed"], json!([]));
    assert_eq!(g["failed"], json!(["range.selectors"]));
    record(dir.path(), &report(5, &[], 1, 3)).unwrap();
    let second = projection(&load(dir.path()).unwrap());
    assert_eq!(second["goals"][5]["fixed"], json!(["range.selectors"]));
    assert_eq!(
        second["goals"][5]["newly_verified"],
        json!(["range.restore"])
    );
    assert_eq!(second["goals"][5]["current"]["passed"], 13);
    assert_eq!(second["observed"]["ranges"]["pages"], 3);
    assert_eq!(second["observed"]["ranges"]["items"], 4);
    assert!(!second.to_string().contains("private"));
    assert!(second["timeline"][0]["metrics"].get("ranges").is_none());
    assert!(record(dir.path(), &report(4, &[], 1, 4)).is_err());
}

#[test]
fn service_results_extend_the_same_history_without_losing_temporal_evidence() {
    let dir = tempdir().unwrap();
    record(dir.path(), &report(5, &[], 1, 1)).unwrap();
    record(dir.path(), &report(6, &[("service.open", "fail")], 1, 2)).unwrap();
    let first = projection(&load(dir.path()).unwrap());
    assert_eq!(first["goals"][1]["failed"], json!(["service.open"]));
    assert_eq!(first["timeline"][0]["metrics"]["ranges"]["pages"], 3);
    assert_eq!(first["goals"][5]["added"], json!(["range.remote"]));
    record(dir.path(), &report(6, &[], 1, 3)).unwrap();
    let last = projection(&load(dir.path()).unwrap());
    assert_eq!(last["goals"][1]["fixed"], json!(["service.open"]));
    assert_eq!(last["latest"]["counts"]["total"], 78);
    assert_eq!(last["observed"]["ranges"]["pages"], 3);
}

#[test]
fn group_evidence_preserves_the_old_inventory_and_checks_physical_counts() {
    let dir = tempdir().unwrap();
    record(dir.path(), &report(6, &[], 1, 1)).unwrap();
    let bytes = report(7, &[], 1, 2);
    for (field, n) in [
        ("durable_commits", 8),
        ("largest_group", 8),
        ("requests", 7),
        ("shared_commits", 4),
    ] {
        let mut bad: Value = serde_json::from_slice(&bytes).unwrap();
        bad["group_publication"][field] = json!(n);
        assert!(record(dir.path(), &serde_json::to_vec(&bad).unwrap()).is_err());
    }
    record(dir.path(), &bytes).unwrap();
    let view = projection(&load(dir.path()).unwrap());
    assert_eq!(view["entries"], 2);
    assert_eq!(view["latest"]["counts"]["total"], 83);
    assert_eq!(view["goals"][1]["added"], json!(["ingest.grouped"]));
    assert_eq!(view["observed"]["group_publication"]["durable_commits"], 3);
    assert!(
        view["timeline"][0]["metrics"]
            .get("group_publication")
            .is_none()
    );
}

#[test]
fn maintenance_requires_complete_control_and_restart_evidence() {
    let dir = tempdir().unwrap();
    record(dir.path(), &report(7, &[], 1, 1)).unwrap();
    let original: Value = serde_json::from_slice(&report(8, &[], 1, 2)).unwrap();
    for (field, value) in [
        ("transactions", 23),
        ("max_batch_transactions", 3),
        ("max_batch_bytes", 9 * 1024 * 1024),
        ("batches", 10),
        ("decoded_bytes", 10000),
    ] {
        let mut changed = original.clone();
        changed["maintenance"]["resumed"][field] = json!(value);
        assert!(
            record(dir.path(), &serde_json::to_vec(&changed).unwrap()).is_err(),
            "{field}"
        );
    }
    record(dir.path(), &report(8, &[], 1, 2)).unwrap();
    let view = projection(&load(dir.path()).unwrap());
    assert_eq!(view["latest"]["counts"]["total"], 90);
    assert_eq!(view["goals"][0]["added"].as_array().unwrap().len(), 6);
    assert_eq!(
        view["goals"][6]["added"],
        json!(["search.auto_equivalence"])
    );
    assert!(view["timeline"][0]["metrics"].get("maintenance").is_none());
    assert_eq!(
        view["observed"]["maintenance"]["resumed"]["transactions"],
        24
    );
}

#[test]
fn invalid_range_work_is_rejected_before_appending() {
    let dir = tempdir().unwrap();
    record(dir.path(), &report(4, &[], 1, 1)).unwrap();
    let original: Value = serde_json::from_slice(&report(5, &[], 1, 2)).unwrap();
    for (field, value) in [
        ("pages", json!(0)),
        ("examined", json!(7)),
        ("empty_pages", json!(2)),
        ("decoded_bytes", json!(u64::MAX)),
        ("restored", json!(false)),
        ("pages", json!(32)),
    ] {
        let mut row = original.clone();
        row["ranges"][0][field] = value;
        assert!(
            record(dir.path(), &serde_json::to_vec(&row).unwrap()).is_err(),
            "{field}"
        );
    }
    assert_eq!(load(dir.path()).unwrap().entries.len(), 1);
}

#[test]
fn rejects_corrupt_entries_and_forged_counts() {
    let temp = tempdir().unwrap();
    let bytes = report(3, &[], 1, 1);
    record(temp.path(), &bytes).unwrap();
    let path = entry_path(temp.path(), 1);
    std::fs::write(&path, b"not json").unwrap();
    assert!(load(temp.path()).is_err());

    let forged = tempdir().unwrap();
    let bytes = report(3, &[], 1, 1);
    record(forged.path(), &bytes).unwrap();
    let path = entry_path(forged.path(), 1);
    let mut entry: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    entry["counts"]["passed"] = json!(0);
    std::fs::write(&path, serde_json::to_vec(&entry).unwrap()).unwrap();
    assert!(load(forged.path()).is_err());

    let renamed = tempdir().unwrap();
    let bytes = report(3, &[], 1, 1);
    record(renamed.path(), &bytes).unwrap();
    let path = entry_path(renamed.path(), 1);
    std::fs::rename(
        &path,
        path.with_file_name(format!("000002-{}.json", digest(2))),
    )
    .unwrap();
    assert!(load(renamed.path()).is_err());
}

#[test]
fn rejects_another_plan_inside_one_history_and_unrelated_dirs() {
    let temp = tempdir().unwrap();
    let first = report(3, &[], 1, 1);
    record(temp.path(), &first).unwrap();
    let second = report(3, &[], 1, 2);
    record(temp.path(), &second).unwrap();
    let path = entry_path(temp.path(), 2);
    let mut entry: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    entry["plan_sha256"] = json!(digest(7));
    std::fs::write(&path, serde_json::to_vec(&entry).unwrap()).unwrap();
    assert!(load(temp.path()).is_err());

    let unrelated = tempdir().unwrap();
    std::fs::write(unrelated.path().join("notes.txt"), b"owner data").unwrap();
    assert!(record(unrelated.path(), &report(3, &[], 1, 1)).is_err());
    assert!(!unrelated.path().join("history.marker").exists());

    let empty = tempdir().unwrap();
    let history = load(empty.path()).unwrap();
    assert!(history.entries.is_empty());
    assert!(empty.path().join("history.marker").exists());
    assert!(empty.path().join("entries").is_dir());
}

#[test]
fn fails_before_recording_inconsistent_status_or_query_evidence() {
    let dir = tempdir().unwrap();
    let mut failed: Value =
        serde_json::from_slice(&report(3, &[("feed.full", "fail")], 1, 2)).unwrap();
    failed["status"] = json!("passed");
    assert!(record(dir.path(), &serde_json::to_vec(&failed).unwrap()).is_err());
    let mut wrong: Value = serde_json::from_slice(&report(3, &[], 1, 2)).unwrap();
    wrong["queries"][0]["automatic"]["path"] = json!("scan");
    assert!(record(dir.path(), &serde_json::to_vec(&wrong).unwrap()).is_err());
    assert!(!dir.path().join("history.marker").exists());
}

#[test]
fn a_different_valid_first_entry_cannot_be_spliced_into_a_chain() {
    let dir = tempdir().unwrap();
    let other = tempdir().unwrap();
    record(dir.path(), &report(3, &[], 1, 2)).unwrap();
    record(dir.path(), &report(3, &[], 1, 3)).unwrap();
    record(other.path(), &report(3, &[], 1, 4)).unwrap();
    let alternative = entry_path(other.path(), 1);
    let first = entry_path(dir.path(), 1);
    std::fs::remove_file(&first).unwrap();
    std::fs::copy(
        &alternative,
        first.with_file_name(alternative.file_name().unwrap()),
    )
    .unwrap();
    assert!(load(dir.path()).is_err());
}
