mod common;

use common::*;

use std::fs;
use std::process::Output;

use serde_json::Value;

fn seeded() -> (tempfile::TempDir, String) {
    let (temp, root) = initialized_store();
    let input = temp.path().join("range.ndjson");
    write_input(&input, TWO_TRANSACTIONS);
    assert_ok(&run(&["ingest", &root, path_str(&input)]));
    (temp, root)
}

fn seeded_deleted() -> (tempfile::TempDir, String) {
    let (temp, root) = seeded();
    let input = temp.path().join("delete.ndjson");
    write_input(
        &input,
        concat!(
            "{\"request_id\":\"tx-3\",\"mutations\":[",
            "{\"entity\":\"a\",\"operation\":{\"kind\":\"delete\",\"reason\":\"retired\"}}]}\n",
        ),
    );
    assert_ok(&run(&["ingest", &root, path_str(&input)]));
    (temp, root)
}

fn stderr_json(output: &Output) -> Value {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let line = stderr.lines().next().unwrap_or_default();
    serde_json::from_str(line)
        .unwrap_or_else(|error| panic!("stderr was not JSON: {error}\n{stderr}"))
}

fn entities(page: &Value) -> Vec<&str> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["entity"].as_str().unwrap())
        .collect()
}

fn usage(args: &[&str]) {
    let output = run(args);
    assert_eq!(
        output.status.code(),
        Some(2),
        "expected usage failure for {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn event_time_coverage_tracks_only_timed_events_independently_of_text() {
    let (_tmp, root) = seeded_deleted();
    let status = stdout_json(&run(&["index", &root, "--time", "--status"]));
    assert_eq!(
        status,
        serde_json::json!({"head":3,"through":3,"timed":2,"complete":true})
    );
    assert_eq!(
        stdout_json(&run(&["index", &root, "--time", "--limit", "1"])),
        status
    );
    assert_eq!(
        stdout_json(&run(&["index", &root, "--status"])),
        Value::Null
    );
    usage(&["index", &root, "--time", "--rebuild"]);
    usage(&["index", &root, "--time", "--status", "--limit", "1"]);
    usage(&["index", &root, "--time", "--limit", "0"]);
}

#[test]
fn legacy_range_wire_format_is_unchanged() {
    let (_temp, root) = seeded();

    let output = run(&["range", &root]);
    assert_ok(&output);
    let lines = stdout_lines(&output);
    assert_eq!(
        lines
            .iter()
            .map(|line| line["entity"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert_eq!(stderr_json(&output)["rows"], 2);
    assert!(stderr_json(&output)["next"].is_null());

    let first = run(&["range", &root, "--rows", "1"]);
    assert_ok(&first);
    assert_eq!(stdout_lines(&first).len(), 1);
    let next = stderr_json(&first)["next"].as_str().unwrap().to_string();
    let second = run(&["range", &root, "--rows", "1", "--after", &next]);
    assert_ok(&second);
    assert_eq!(stdout_lines(&second)[0]["entity"], "b");

    let envelope = stdout_json(&run(&["range", &root, "--envelope"]));
    assert_eq!(envelope["items"].as_array().unwrap().len(), 2);
    assert!(envelope.get("selector").is_none());
    assert!(envelope.get("kind").is_none());

    assert_ok(&run(&["fork", &root, "feature"]));
    let branch = stdout_json(&run(&["range", &root, "--branch", "feature"]));
    assert_eq!(branch["cut"]["branch"], "feature");
    assert_eq!(entities(&branch), ["a", "b"]);
    assert!(branch.get("selector").is_none());
    assert!(branch.get("kind").is_none());
}

#[test]
fn enhanced_range_emits_one_page_with_selector_and_kind() {
    let (_temp, root) = seeded();

    let page = stdout_json(&run(&["range", &root, "--selector", "latest"]));
    assert_eq!(page["selector"], "latest");
    assert_eq!(page["kind"], "live");
    assert_eq!(page["cut"]["branch"], "main");
    assert_eq!(entities(&page), ["a", "b"]);
    assert!(page["next"].is_null());
    assert!(page["examined"].as_u64().unwrap_or(0) >= 2);
    assert!(page["decoded_bytes"].as_u64().is_some());

    let all = stdout_json(&run(&["range", &root, "--selector", "all"]));
    assert_eq!(all["selector"], "all");
    assert_eq!(all["kind"], "any");
    assert_eq!(entities(&all), ["a", "a", "b"]);
    let ids = all["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"]["transaction"].as_u64().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(ids, vec![1u64, 2, 1]);

    let exact = stdout_json(&run(&[
        "range",
        &root,
        "--selector",
        "exact:2:0",
        "--pretty",
        "--envelope",
    ]));
    assert_eq!(exact["items"][0]["operation"]["payload"], "three");
}

#[test]
fn enhanced_changes_ranges_are_half_open_and_ordered() {
    let (_temp, root) = seeded();

    let recorded = stdout_json(&run(&["range", &root, "--changes", "recorded:1:2"]));
    assert_eq!(recorded["selector"], "changes:recorded:1:2");
    assert_eq!(recorded["kind"], "any");
    assert_eq!(entities(&recorded), ["a", "b"]);
    assert_eq!(recorded["items"][0]["operation"]["payload"], "one");
    assert_eq!(recorded["items"][1]["operation"]["payload"], "two");

    let event = stdout_json(&run(&["range", &root, "--changes", "event-time:1:2"]));
    assert_eq!(event["selector"], "changes:event-time:1:2");
    assert_eq!(entities(&event), ["a"]);
    assert_eq!(event["items"][0]["operation"]["payload"], "one");

    let timed = stdout_json(&run(&["range", &root, "--selector", "event-time:2"]));
    assert_eq!(entities(&timed), ["a"]);
    assert_eq!(timed["items"][0]["operation"]["payload"], "three");
}

#[test]
fn enhanced_kinds_and_contains_filter_after_selection() {
    let (_temp, root) = seeded_deleted();

    let latest = stdout_json(&run(&["range", &root, "--selector", "latest"]));
    assert_eq!(latest["kind"], "live");
    assert_eq!(entities(&latest), ["b"], "latest skips a deleted entity");

    let legacy = run(&["range", &root]);
    assert_ok(&legacy);
    assert_eq!(
        stdout_lines(&legacy)
            .iter()
            .map(|line| line["entity"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["b"],
        "legacy range still skips tombstones"
    );

    let any = stdout_json(&run(&[
        "range",
        &root,
        "--selector",
        "latest",
        "--kind",
        "any",
    ]));
    assert_eq!(entities(&any), ["a", "b"]);
    assert_eq!(any["items"][0]["operation"]["kind"], "delete");

    let deletes = stdout_json(&run(&[
        "range",
        &root,
        "--selector",
        "all",
        "--kind",
        "delete",
    ]));
    assert_eq!(entities(&deletes), ["a"]);
    assert_eq!(deletes["items"][0]["operation"]["reason"], "retired");

    let puts = stdout_json(&run(&[
        "range",
        &root,
        "--selector",
        "all",
        "--kind",
        "put",
    ]));
    assert_eq!(puts["items"].as_array().unwrap().len(), 3);

    let payloads = stdout_json(&run(&[
        "range",
        &root,
        "--selector",
        "all",
        "--contains",
        "thr",
    ]));
    assert_eq!(payloads["items"].as_array().unwrap().len(), 1);
    assert_eq!(payloads["items"][0]["operation"]["payload"], "three");

    let reason = stdout_json(&run(&[
        "range",
        &root,
        "--selector",
        "all",
        "--contains",
        "retired",
    ]));
    assert!(
        reason["items"].as_array().unwrap().is_empty(),
        "contains never matches a deletion reason"
    );
}

#[test]
fn enhanced_key_bounds_and_prefix_are_half_open() {
    let (_temp, root) = seeded();

    assert_eq!(
        entities(&stdout_json(&run(&["range", &root, "--from", "b"]))),
        ["b"]
    );
    assert_eq!(
        entities(&stdout_json(&run(&[
            "range", &root, "--from", "a", "--to", "b"
        ]))),
        ["a"]
    );
    assert_eq!(
        entities(&stdout_json(&run(&["range", &root, "--prefix", "a"]))),
        ["a"]
    );

    usage(&["range", &root, "--from", "b", "--to", "b"]);
    usage(&["range", &root, "--from", "c", "--to", "b"]);
    usage(&["range", &root, "--from", ""]);
    usage(&["range", &root, "--prefix", "a", "--from", "a"]);
}

#[test]
fn enhanced_cursor_repeats_the_query_and_refuses_changes() {
    let (_temp, root) = seeded();

    let first = stdout_json(&run(&[
        "range",
        &root,
        "--selector",
        "all",
        "--kind",
        "put",
        "--rows",
        "1",
    ]));
    assert_eq!(first["items"].as_array().unwrap().len(), 1);
    let token = first["next"]
        .as_str()
        .expect("partial page offers a cursor");

    let second = stdout_json(&run(&[
        "range",
        &root,
        "--selector",
        "all",
        "--kind",
        "put",
        "--rows",
        "5",
        "--cursor",
        token,
    ]));
    assert_eq!(entities(&second), ["a", "b"]);
    assert!(second["next"].is_null());

    let changed = run(&[
        "range",
        &root,
        "--selector",
        "latest",
        "--kind",
        "put",
        "--cursor",
        token,
    ]);
    assert_eq!(changed.status.code(), Some(1), "a changed query must fail");

    let no_kind = run(&["range", &root, "--selector", "all", "--cursor", token]);
    assert_eq!(no_kind.status.code(), Some(1), "a changed filter must fail");

    usage(&["range", &root, "--cursor", ""]);
    usage(&["range", &root, "--contains", "x", "--after", "a"]);
}

#[test]
fn enhanced_range_reads_forks_and_isolates_main() {
    let (temp, root) = seeded();
    assert_ok(&run(&["fork", &root, "feature"]));
    let cut_output = run(&["pin", &root, "--branch", "feature"]);
    assert_ok(&cut_output);
    let cut = temp.path().join("feature-cut.json");
    fs::write(&cut, &cut_output.stdout).unwrap();
    let write = temp.path().join("branch-write.json");
    fs::write(
        &write,
        concat!(
            "{\"request_id\":\"branch-1\",\"mutations\":[",
            "{\"entity\":\"c\",\"event_time\":9,\"operation\":{\"kind\":\"put\",\"payload\":\"branch\"}}]}",
        ),
    )
    .unwrap();
    assert_ok(&run(&[
        "transact",
        &root,
        path_str(&write),
        "--branch",
        "feature",
        "--cut",
        path_str(&cut),
    ]));

    let branch = stdout_json(&run(&[
        "range",
        &root,
        "--branch",
        "feature",
        "--selector",
        "all",
    ]));
    assert_eq!(branch["cut"]["branch"], "feature");
    assert_eq!(branch["selector"], "all");
    assert_eq!(entities(&branch), ["a", "a", "b", "c"]);
    assert_eq!(branch["items"][3]["origin"], "feature");
    assert_eq!(branch["items"][0]["origin"], "main");

    let main = stdout_json(&run(&["range", &root, "--selector", "all"]));
    assert_eq!(entities(&main), ["a", "a", "b"]);

    let first = stdout_json(&run(&[
        "range",
        &root,
        "--branch",
        "feature",
        "--selector",
        "all",
        "--rows",
        "1",
    ]));
    let token = first["next"].as_str().expect("branch page offers a cursor");
    let second = stdout_json(&run(&[
        "range",
        &root,
        "--branch",
        "feature",
        "--selector",
        "all",
        "--rows",
        "9",
        "--cursor",
        token,
    ]));
    assert_eq!(second["cut"]["branch"], "feature");
    assert_eq!(second["items"].as_array().unwrap().len(), 3);
}

#[test]
fn enhanced_range_rejects_a_foreign_main_cut() {
    let (temp, root) = seeded();
    let (_other, other_root) = initialized_store();
    let foreign = run(&["pin", &other_root]);
    assert_ok(&foreign);
    let cut = temp.path().join("foreign-cut.json");
    fs::write(&cut, &foreign.stdout).unwrap();

    let output = run(&["range", &root, "--contains", "one", "--cut", path_str(&cut)]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("store_id"),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn enhanced_range_rejects_bad_selectors_ranges_and_kinds() {
    let (_temp, root) = seeded();
    for args in [
        vec!["range", root.as_str(), "--selector", "newest"],
        vec!["range", root.as_str(), "--selector", "exact:1"],
        vec!["range", root.as_str(), "--changes", "recorded:0:2"],
        vec!["range", root.as_str(), "--changes", "recorded:2:2"],
        vec!["range", root.as_str(), "--changes", "event-time:2:1"],
        vec!["range", root.as_str(), "--changes", "utc:1:2"],
        vec!["range", root.as_str(), "--kind", "tombstone"],
        vec![
            "range",
            root.as_str(),
            "--selector",
            "all",
            "--changes",
            "recorded:1:2",
        ],
    ] {
        usage(&args);
    }
}
