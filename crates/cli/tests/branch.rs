mod common;

use common::*;

use std::fs;
use std::path::PathBuf;

fn seeded_store() -> (tempfile::TempDir, String) {
    let (temp, root) = initialized_store();
    let input = temp.path().join("base.ndjson");
    write_input(&input, TWO_TRANSACTIONS);
    assert_ok(&run(&["ingest", &root, path_str(&input)]));
    (temp, root)
}

fn branch_cut(temp: &tempfile::TempDir, root: &str, name: &str) -> PathBuf {
    let output = run(&["pin", root, "--branch", name]);
    assert_ok(&output);
    let path = temp.path().join(format!("{name}-cut.json"));
    fs::write(&path, &output.stdout).expect("write branch cut");
    path
}

fn request(temp: &tempfile::TempDir, name: &str, body: &str) -> PathBuf {
    let path = temp.path().join(name);
    fs::write(&path, body).expect("write request");
    path
}

fn point(root: &str, entity: &str, extra: &[&str]) -> serde_json::Value {
    let mut args = vec!["point", root, entity];
    args.extend_from_slice(extra);
    let output = run(&args);
    assert_ok(&output);
    stdout_json(&output)
}

#[test]
fn fork_lists_pins_and_reads_a_sparse_branch() {
    let (temp, root) = seeded_store();
    let fork = run(&["fork", &root, "feature"]);
    assert_ok(&fork);
    let info = stdout_json(&fork);
    assert_eq!(info["name"], "feature");
    assert_eq!(info["parent"]["branch"], "main");
    assert_eq!(info["parent"]["sequence"], 2);
    assert_eq!(info["depth"], 1);
    assert_eq!(info["head"], 2);
    assert_eq!(info["own_events"], 0);
    assert_eq!(info["own_payload_bytes"], 0);
    assert_eq!(info["own_frame_bytes"], 0);
    assert_eq!(info["store_id"].as_array().map(Vec::len), Some(16));
    assert_eq!(info["branch_id"].as_array().map(Vec::len), Some(16));
    assert_ne!(info["store_id"], info["branch_id"]);

    let list = stdout_json(&run(&["branches", &root]));
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["items"][0]["name"], "feature");
    assert!(list["next"].is_null());
    assert_eq!(
        stdout_json(&run(&["branches", &root, "--rows", "1"]))["items"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );

    let pinned = stdout_json(&run(&["pin", &root, "--branch", "feature"]));
    assert_eq!(pinned["branch"], "feature");
    assert_eq!(pinned["sequence"], 2);
    assert_eq!(pinned["branch_id"], info["branch_id"]);
    assert_eq!(pinned["store_id"], info["store_id"]);

    let cut = branch_cut(&temp, &root, "feature");
    let latest = point(
        &root,
        "a",
        &["--branch", "feature", "--cut", path_str(&cut)],
    );
    assert_eq!(latest["cut"]["branch"], "feature");
    assert_eq!(latest["version"]["entity"], "a");
    assert_eq!(latest["version"]["operation"]["payload"], "three");
    assert_eq!(latest["version"]["origin"], "main");
    assert_eq!(latest["version"]["id"]["transaction"], 2);

    let oldest = point(
        &root,
        "a",
        &["--branch", "feature", "--selector", "oldest", "--at", "2"],
    );
    assert_eq!(oldest["version"]["operation"]["payload"], "one");

    let missing = point(&root, "missing", &["--branch", "feature", "--at", "2"]);
    assert!(missing["version"].is_null());
    assert_eq!(missing["cut"]["branch"], "feature");

    let history = stdout_json(&run(&[
        "history", &root, "a", "--branch", "feature", "--rows", "2",
    ]));
    assert_eq!(history["cut"]["branch"], "feature");
    assert_eq!(history["items"].as_array().unwrap().len(), 2);
    assert_eq!(history["items"][0]["origin"], "main");
    assert!(history["next"].is_null());
    assert!(history["decoded_bytes"].as_u64().is_some());

    let feed = stdout_json(&run(&["feed", &root, "--branch", "feature"]));
    assert_eq!(feed["cut"]["branch"], "feature");
    assert_eq!(feed["items"].as_array().unwrap().len(), 2);
    assert_eq!(feed["items"][0]["origin"], "main");
    assert!(feed["items"][0]["order"]["main"].as_u64().is_some());
    assert!(feed["items"][0]["events"].as_array().is_some());

    let range = stdout_json(&run(&["range", &root, "--branch", "feature"]));
    let entities = range["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["entity"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(entities, ["a", "b"]);

    let audit = stdout_json(&run(&["audit", &root, "--branch", "feature"]));
    assert_eq!(audit["cut"]["branch"], "feature");
    assert_eq!(audit["transactions"], 2);
    assert_eq!(audit["events"], 3);
    assert_eq!(audit["logical_payload_bytes"], 11);
    assert!(audit["next"].is_null());
}

#[test]
fn branch_writes_are_isolated_retained_and_guarded() {
    let (temp, root) = seeded_store();
    assert_ok(&run(&["fork", &root, "feature"]));
    let cut = branch_cut(&temp, &root, "feature");

    let write = request(
        &temp,
        "branch-write.json",
        concat!(
            "{\"request_id\":\"branch-1\",\"conditions\":[{\"kind\":\"head\"}],",
            "\"mutations\":[{\"entity\":\"a\",\"operation\":{\"kind\":\"put\",\"payload\":\"branch-four\"}}]}"
        ),
    );
    let first = run(&[
        "transact",
        &root,
        path_str(&write),
        "--branch",
        "feature",
        "--cut",
        path_str(&cut),
    ]);
    assert_ok(&first);
    let outcome = stdout_json(&first);
    assert_eq!(outcome["status"], "committed");
    assert_eq!(outcome["branch"], "feature");
    assert_eq!(outcome["base"], 2);
    assert_eq!(outcome["sequence"], 3);
    assert!(outcome["order"]["main"].as_u64().is_some());

    assert_eq!(point(&root, "a", &[])["operation"]["payload"], "three");
    let branched = point(&root, "a", &["--branch", "feature", "--at", "3"]);
    assert_eq!(branched["version"]["operation"]["payload"], "branch-four");
    assert_eq!(branched["version"]["origin"], "feature");
    assert_eq!(branched["version"]["predecessor_origin"], "main");

    let replay = run(&[
        "transact",
        &root,
        path_str(&write),
        "--branch",
        "feature",
        "--cut",
        path_str(&cut),
    ]);
    assert_ok(&replay);
    assert_eq!(stdout_json(&replay)["sequence"], 3);

    assert!(stdout_json(&run(&["outcome", &root, "branch-1"])).is_null());
    let retained = stdout_json(&run(&["outcome", &root, "branch-1", "--branch", "feature"]));
    assert_eq!(retained["status"], "committed");
    assert_eq!(retained["branch"], "feature");

    // A fresh branch from the same main base never sees the sibling write.
    assert_ok(&run(&["fork", &root, "sibling", "--at", "2"]));
    let sibling = point(&root, "a", &["--branch", "sibling", "--at", "2"]);
    assert_eq!(sibling["version"]["operation"]["payload"], "three");

    let stale = request(
        &temp,
        "branch-conflict.json",
        concat!(
            "{\"request_id\":\"branch-conflict\",",
            "\"conditions\":[{\"kind\":\"version\",\"entity\":\"a\",",
            "\"version\":{\"transaction\":2,\"ordinal\":0}}],",
            "\"mutations\":[{\"entity\":\"a\",\"operation\":{\"kind\":\"put\",\"payload\":\"stale\"}}]}"
        ),
    );
    let conflict = run(&[
        "transact",
        &root,
        path_str(&stale),
        "--branch",
        "feature",
        "--cut",
        path_str(&cut),
    ]);
    assert_eq!(conflict.status.code(), Some(3));
    assert_eq!(stdout_json(&conflict)["status"], "conflict");
    assert!(
        String::from_utf8_lossy(&conflict.stderr).contains("transaction conflicted"),
        "stderr: {}",
        String::from_utf8_lossy(&conflict.stderr)
    );
    let conflict_outcome = stdout_json(&run(&[
        "outcome",
        &root,
        "branch-conflict",
        "--branch",
        "feature",
    ]));
    assert_eq!(conflict_outcome["status"], "conflict");
}

#[test]
fn branch_search_scans_ancestry_and_resumes_its_pinned_position() {
    let (temp, root) = initialized_store();
    let input = temp.path().join("search.ndjson");
    write_input(
        &input,
        concat!(
            "{\"request_id\":\"s-1\",\"mutations\":[{\"entity\":\"a\",\"operation\":{\"kind\":\"put\",\"payload\":\"alpha one\"}}]}\n",
            "{\"request_id\":\"s-2\",\"mutations\":[{\"entity\":\"b\",\"operation\":{\"kind\":\"put\",\"payload\":\"alpha two\"}}]}\n",
        ),
    );
    assert_ok(&run(&["ingest", &root, path_str(&input)]));
    assert_ok(&run(&["fork", &root, "feature"]));
    let cut = branch_cut(&temp, &root, "feature");
    let write = request(
        &temp,
        "search-write.json",
        concat!(
            "{\"request_id\":\"s-3\",\"mutations\":[",
            "{\"entity\":\"c\",\"operation\":{\"kind\":\"put\",\"payload\":\"alpha three\"}}]}"
        ),
    );
    assert_ok(&run(&[
        "transact",
        &root,
        path_str(&write),
        "--branch",
        "feature",
        "--cut",
        path_str(&cut),
    ]));

    let page = stdout_json(&run(&["search", &root, "alpha", "--branch", "feature"]));
    assert_eq!(page["branch"], "feature");
    assert_eq!(page["path"], "scan");
    assert_eq!(page["cut"]["branch"], "feature");
    assert_eq!(page["cut"]["sequence"], 3);
    assert_eq!(page["documents"], 3);
    assert_eq!(page["total_hits"], 3);
    assert_eq!(page["items"].as_array().unwrap().len(), 3);
    assert!(
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["version"]["entity"] == "c" && item["version"]["origin"] == "feature"),
        "branch-local version keeps its origin"
    );

    let main_page = stdout_json(&run(&["search", &root, "alpha"]));
    assert_eq!(main_page["branch"], "main");
    assert_eq!(main_page["total_hits"], 2);

    let first = stdout_json(&run(&[
        "search", &root, "alpha", "--branch", "feature", "--rows", "1",
    ]));
    let token = first["next"]
        .as_str()
        .expect("first page cursor")
        .to_string();
    assert_eq!(first["cut"]["sequence"], 3);

    // A branch write after the first page must not move the resumed boundary.
    let later = request(
        &temp,
        "search-later.json",
        concat!(
            "{\"request_id\":\"s-4\",\"mutations\":[",
            "{\"entity\":\"d\",\"operation\":{\"kind\":\"put\",\"payload\":\"alpha four\"}}]}"
        ),
    );
    assert_ok(&run(&[
        "transact",
        &root,
        path_str(&later),
        "--branch",
        "feature",
        "--at",
        "3",
    ]));
    assert_eq!(
        point(&root, "d", &["--branch", "feature"])["version"]["origin"],
        "feature"
    );

    let resumed = stdout_json(&run(&[
        "search", &root, "alpha", "--branch", "feature", "--rows", "1", "--after", &token,
    ]));
    assert_eq!(resumed["cut"]["sequence"], 3);
    assert!(
        resumed["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["version"]["entity"] != "d"),
        "resume must stay at the pinned branch cut"
    );

    let scanned = stdout_json(&run(&[
        "search", &root, "alpha", "--branch", "feature", "--scan", "--rows", "1",
    ]));
    assert_eq!(scanned["path"], "scan");
}

#[test]
fn main_wire_is_unchanged_and_branch_flags_are_strict() {
    let (temp, root) = seeded_store();
    let plain_point = point(&root, "a", &[]);
    let named_main = point(&root, "a", &["--branch", "main"]);
    assert_eq!(plain_point, named_main);
    assert!(plain_point.get("cut").is_none());

    let plain_history = run(&["history", &root, "a"]);
    assert_ok(&plain_history);
    assert_eq!(stdout_lines(&plain_history).len(), 2);
    let main_history = run(&["history", &root, "a", "--branch", "main"]);
    assert_ok(&main_history);
    assert_eq!(main_history.stdout, plain_history.stdout);

    let plain_pin = stdout_json(&run(&["pin", &root]));
    assert!(plain_pin.get("branch").is_none());
    assert!(plain_pin.get("branch_id").is_none());

    for args in [
        vec!["ingest", &root, "-", "--branch", "main"],
        vec!["import", &root, "missing", "cursor", "--branch", "main"],
        vec!["index", &root, "--branch", "main"],
        vec!["subscribe", &root, "orders", "--branch", "main"],
        vec!["poll", &root, "orders", "--branch", "main"],
    ] {
        let output = run(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("main-only"),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    assert_eq!(run(&["fork", &root, "main"]).status.code(), Some(2));
    assert_eq!(
        run(&["branches", &root, "--rows", "0"]).status.code(),
        Some(2)
    );
    assert_eq!(
        run(&["branches", &root, "--rows", "257"]).status.code(),
        Some(2)
    );

    let cut_path = temp.path().join("plain-cut.json");
    fs::write(&cut_path, stdout_json(&run(&["pin", &root])).to_string()).expect("write main cut");
    assert_eq!(
        run(&[
            "fork",
            &root,
            "both",
            "--at",
            "1",
            "--cut",
            path_str(&cut_path)
        ])
        .status
        .code(),
        Some(2)
    );
    let from_main = run(&[
        "fork",
        &root,
        "feature",
        "--from",
        "main",
        "--cut",
        path_str(&cut_path),
    ]);
    assert_ok(&from_main);

    let other = temp.path().join("other-store");
    assert_ok(&run(&["init", path_str(&other)]));
    let other_cut = temp.path().join("other-cut.json");
    fs::write(
        &other_cut,
        stdout_json(&run(&["pin", path_str(&other)])).to_string(),
    )
    .expect("write foreign cut");
    let foreign = run(&["fork", &root, "foreign", "--cut", path_str(&other_cut)]);
    assert_eq!(foreign.status.code(), Some(1));

    assert_ok(&run(&["fork", &root, "alpha"]));
    assert_ok(&run(&["fork", &root, "beta"]));
    let alpha_cut = branch_cut(&temp, &root, "alpha");
    let mismatch = run(&[
        "point",
        &root,
        "a",
        "--branch",
        "beta",
        "--cut",
        path_str(&alpha_cut),
    ]);
    assert_eq!(mismatch.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&mismatch.stderr).contains("not"),
        "stderr: {}",
        String::from_utf8_lossy(&mismatch.stderr)
    );

    let first = stdout_json(&run(&["fork", &root, "idem"]));
    let second = stdout_json(&run(&["fork", &root, "idem"]));
    assert_eq!(first["branch_id"], second["branch_id"]);
    assert_eq!(
        run(&["fork", &root, "idem", "--at", "1"]).status.code(),
        Some(1)
    );
}
