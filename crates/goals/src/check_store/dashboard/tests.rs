use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tempfile::tempdir;

use super::record;
use super::store::History;

fn ids(version: u8) -> Vec<&'static str> {
    crate::check_store::progress::inventory(&format!("qoredb-goals/check-store-report/v{version}"))
        .unwrap()
}

fn digest(seed: u8) -> String {
    format!("{:02x}", seed).repeat(32)
}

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
    json!({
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
    })
    .to_string()
    .into_bytes()
}

fn projection(history: &History) -> Value {
    serde_json::to_value(super::view::build(&history.entries)).unwrap()
}

fn entry_path(dir: &Path, sequence: u64) -> PathBuf {
    std::fs::read_dir(dir.join("entries"))
        .unwrap()
        .map(|r| r.unwrap())
        .find(|f| {
            f.file_name()
                .to_string_lossy()
                .starts_with(&format!("{sequence:06}-"))
        })
        .unwrap()
        .path()
}

fn load(dir: &Path) -> Result<History, qoredb_goals::GoalError> {
    History::open(dir, true)
}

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
