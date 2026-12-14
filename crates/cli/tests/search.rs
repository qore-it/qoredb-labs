mod common;

use common::*;

use std::fs;

const CORPUS: &str = concat!(
    "{\"request_id\":\"tx-1\",\"mutations\":[",
    "{\"entity\":\"a\",\"event_time\":1,\"operation\":{\"kind\":\"put\",\"payload\":\"one\"}}]}\n",
    "{\"request_id\":\"tx-2\",\"mutations\":[",
    "{\"entity\":\"a\",\"event_time\":2,\"operation\":{\"kind\":\"put\",\"payload\":\"three\"}},",
    "{\"entity\":\"b\",\"event_time\":2,\"operation\":{\"kind\":\"put\",\"payload\":\"two\"}}]}\n",
);

const ALPHA_CORPUS: &str = concat!(
    "{\"request_id\":\"tx-1\",\"mutations\":[{\"entity\":\"a\",\"operation\":{\"kind\":\"put\",\"payload\":\"alpha one\"}}]}\n",
    "{\"request_id\":\"tx-2\",\"mutations\":[{\"entity\":\"b\",\"operation\":{\"kind\":\"put\",\"payload\":\"alpha two\"}}]}\n",
    "{\"request_id\":\"tx-3\",\"mutations\":[{\"entity\":\"c\",\"operation\":{\"kind\":\"put\",\"payload\":\"alpha three\"}}]}\n",
);

fn ingest(root: &str, path: &std::path::Path, body: &str) {
    write_input(path, body);
    assert_ok(&run(&["ingest", root, path_str(path)]));
}

fn advance(temp: &tempfile::TempDir, root: &str, body: &str) {
    let path = temp.path().join("advance.ndjson");
    ingest(root, &path, body);
}

#[test]
fn index_builds_and_search_reads_the_latest_view() {
    let (temp, root) = initialized_store();
    let input = temp.path().join("corpus.ndjson");
    ingest(&root, &input, CORPUS);

    let index = run(&["index", &root]);
    assert_ok(&index);
    let progress = stdout_json(&index);
    assert_eq!(progress["head"], 2);
    assert_eq!(progress["through"], 2);
    assert_eq!(progress["complete"], true);

    let hit = stdout_json(&run(&["search", &root, "Three"]));
    assert_eq!(hit["branch"], "main");
    assert_eq!(hit["selector"], "latest");
    assert_eq!(hit["terms"], serde_json::json!(["three"]));
    assert_eq!(hit["path"], "index");
    assert_eq!(hit["cut"]["sequence"], 2);
    assert!(
        hit["cut"]["store_id"]
            .as_array()
            .is_some_and(|bytes| bytes.len() == 16)
    );
    assert_eq!(hit["documents"], 2);
    assert_eq!(hit["total_hits"], 1);
    assert_eq!(hit["items"].as_array().unwrap().len(), 1);
    let item = &hit["items"][0];
    assert_eq!(item["version"]["entity"], "a");
    assert_eq!(item["version"]["id"]["transaction"], 2);
    assert_eq!(item["version"]["operation"]["payload"], "three");
    assert!(item["score"]["numerator"].as_u64().is_some());
    assert!(
        item["score"]["denominator"]
            .as_u64()
            .is_some_and(|denominator| denominator > 0)
    );
    assert!(hit["next"].is_null());
    assert!(hit["examined"].as_u64().is_some());
    assert!(hit["decoded_bytes"].as_u64().is_some());

    // The current version of `a` is "three"; selection precedes matching.
    let stale = stdout_json(&run(&["search", &root, "one"]));
    assert_eq!(stale["total_hits"], 0);
    assert!(stale["items"].as_array().unwrap().is_empty());
    assert_eq!(stale["documents"], 2);

    // Every query term must match one selected version.
    let both = stdout_json(&run(&["search", &root, "two one"]));
    assert_eq!(both["terms"], serde_json::json!(["one", "two"]));
    assert_eq!(both["total_hits"], 0);

    // History still reaches the older version.
    let history = stdout_json(&run(&["search", &root, "one", "--selector", "all"]));
    assert_eq!(history["selector"], "all");
    assert_eq!(history["documents"], 3);
    assert_eq!(history["items"].as_array().unwrap().len(), 1);
    assert_eq!(history["items"][0]["version"]["id"]["transaction"], 1);

    let pretty = run(&["search", &root, "three", "--pretty"]);
    assert_ok(&pretty);
    let pretty_value = stdout_json(&pretty);
    assert_eq!(pretty_value["items"].as_array().unwrap().len(), 1);
}

#[test]
fn ranking_prefers_higher_term_frequency() {
    let (temp, root) = initialized_store();
    let input = temp.path().join("ranking.ndjson");
    ingest(
        &root,
        &input,
        concat!(
            "{\"request_id\":\"tx-1\",\"mutations\":[{\"entity\":\"a\",\"operation\":{\"kind\":\"put\",\"payload\":\"alpha\"}}]}\n",
            "{\"request_id\":\"tx-2\",\"mutations\":[{\"entity\":\"b\",\"operation\":{\"kind\":\"put\",\"payload\":\"alpha alpha alpha\"}}]}\n",
        ),
    );
    assert_ok(&run(&["index", &root]));

    let page = stdout_json(&run(&["search", &root, "alpha"]));
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(page["total_hits"], 2);
    assert_eq!(page["documents"], 2);
    assert_eq!(
        items[0]["version"]["entity"], "b",
        "higher term frequency ranks first"
    );
    assert_eq!(items[1]["version"]["entity"], "a");
    assert!(
        items[0]["score"]["numerator"].as_u64().unwrap()
            * items[1]["score"]["denominator"].as_u64().unwrap()
            > items[1]["score"]["numerator"].as_u64().unwrap()
                * items[0]["score"]["denominator"].as_u64().unwrap(),
        "score ordering agrees with the reported fractions"
    );
}

#[test]
fn partial_indexing_resumes_and_a_stale_index_still_answers() {
    let (temp, root) = initialized_store();
    let input = temp.path().join("corpus.ndjson");
    ingest(&root, &input, CORPUS);

    // No index yet: the engine answers from an exact scan.
    let scanned = stdout_json(&run(&["search", &root, "three"]));
    assert_eq!(scanned["path"], "scan");
    assert_eq!(scanned["items"].as_array().unwrap().len(), 1);
    assert!(stdout_json(&run(&["index", &root, "--status"])).is_null());

    let partial = stdout_json(&run(&["index", &root, "--limit", "1"]));
    assert_eq!(partial["through"], 1);
    assert_eq!(partial["complete"], false);
    let fallback = stdout_json(&run(&["search", &root, "three"]));
    assert_eq!(fallback["path"], "scan");
    assert_eq!(fallback["items"], scanned["items"]);

    let resumed = stdout_json(&run(&["index", &root]));
    assert_eq!(resumed["through"], 2);
    assert_eq!(resumed["complete"], true);

    let indexed = stdout_json(&run(&["search", &root, "three"]));
    assert_eq!(indexed["path"], "index");
    assert_eq!(indexed["items"], scanned["items"], "scan and index agree");

    let forced = stdout_json(&run(&["search", &root, "three", "--scan"]));
    assert_eq!(forced["path"], "scan");
    assert_eq!(forced["items"], indexed["items"]);

    advance(
        &temp,
        &root,
        "{\"request_id\":\"tx-3\",\"mutations\":[{\"entity\":\"d\",\"operation\":{\"kind\":\"put\",\"payload\":\"delta\"}}]}\n",
    );
    let delta = stdout_json(&run(&["search", &root, "delta"]));
    assert_eq!(delta["path"], "index");
    assert_eq!(delta["items"][0]["version"]["entity"], "d");
    assert_eq!(delta["cut"]["sequence"], 3);
    let status = stdout_json(&run(&["index", &root, "--status"]));
    assert_eq!(status["through"], 3);
    let reset = stdout_json(&run(&["index", &root, "--rebuild", "--limit", "2"]));
    assert_eq!(reset["through"], 2);
    assert_eq!(reset["complete"], false);
    assert_eq!(stdout_json(&run(&["index", &root, "--status"])), reset);
    assert_eq!(stdout_json(&run(&["index", &root])), status);
}

#[test]
fn an_empty_store_can_be_indexed_and_keeps_up_with_later_commits() {
    let (temp, root) = initialized_store();

    let empty = stdout_json(&run(&["index", &root]));
    assert_eq!(empty["head"], 0);
    assert_eq!(empty["through"], 0);
    assert_eq!(empty["complete"], true);

    let nothing = stdout_json(&run(&["search", &root, "three"]));
    assert_eq!(nothing["total_hits"], 0);
    assert!(nothing["items"].as_array().unwrap().is_empty());

    let input = temp.path().join("corpus.ndjson");
    ingest(&root, &input, CORPUS);
    let hit = stdout_json(&run(&["search", &root, "three"]));
    assert_eq!(hit["items"].as_array().unwrap().len(), 1);
    assert_eq!(hit["items"][0]["version"]["entity"], "a");
    assert_eq!(hit["cut"]["sequence"], 2);
}

#[test]
fn an_after_token_pins_the_cut_across_later_writes() {
    let (temp, root) = initialized_store();
    let input = temp.path().join("alpha.ndjson");
    ingest(&root, &input, ALPHA_CORPUS);
    assert_ok(&run(&["index", &root]));

    let first = stdout_json(&run(&["search", &root, "alpha", "--rows", "1"]));
    assert_eq!(first["cut"]["sequence"], 3);
    assert_eq!(first["total_hits"], 3);
    assert_eq!(first["items"].as_array().unwrap().len(), 1);
    let next = first["next"]
        .as_str()
        .expect("a partial page offers an opaque cursor")
        .to_string();
    let pinned = first["cut"].clone();

    advance(
        &temp,
        &root,
        "{\"request_id\":\"tx-4\",\"mutations\":[{\"entity\":\"d\",\"operation\":{\"kind\":\"put\",\"payload\":\"alpha four\"}}]}\n",
    );

    let second = stdout_json(&run(&[
        "search", &root, "alpha", "--rows", "1", "--after", &next,
    ]));
    assert_eq!(second["cut"], pinned, "the cursor pins its own cut");
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    assert_eq!(second["items"][0]["version"]["entity"], "b");
    assert_eq!(
        second["total_hits"], 3,
        "later writes stay outside the page"
    );

    let anchored = stdout_json(&run(&[
        "search", &root, "alpha", "--rows", "1", "--after", &next, "--at", "3",
    ]));
    assert_eq!(
        anchored["cut"], pinned,
        "an explicit cut is honoured as given"
    );
    assert_eq!(anchored["items"], second["items"]);

    let fresh = stdout_json(&run(&["search", &root, "alpha"]));
    assert_eq!(fresh["cut"]["sequence"], 4);
    assert_eq!(fresh["total_hits"], 4);
}

#[test]
fn deletions_are_not_hits_and_delete_reasons_are_not_indexed() {
    let (temp, root) = initialized_store();
    let input = temp.path().join("deletes.ndjson");
    ingest(
        &root,
        &input,
        concat!(
            "{\"request_id\":\"tx-1\",\"mutations\":[{\"entity\":\"a\",\"operation\":{\"kind\":\"put\",\"payload\":\"kept alpha\"}}]}\n",
            "{\"request_id\":\"tx-2\",\"mutations\":[{\"entity\":\"b\",\"operation\":{\"kind\":\"put\",\"payload\":\"alpha text\"}}]}\n",
            "{\"request_id\":\"tx-3\",\"mutations\":[{\"entity\":\"a\",\"operation\":{\"kind\":\"delete\",\"reason\":\"alpha removed\"}}]}\n",
        ),
    );
    assert_ok(&run(&["index", &root]));

    let latest = stdout_json(&run(&["search", &root, "alpha"]));
    assert_eq!(latest["documents"], 1);
    assert_eq!(latest["total_hits"], 1);
    assert_eq!(latest["items"][0]["version"]["entity"], "b");

    let history = stdout_json(&run(&["search", &root, "alpha", "--selector", "all"]));
    let items = history["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    for item in items {
        assert_ne!(item["version"]["operation"]["kind"], "delete");
    }

    let reason = stdout_json(&run(&["search", &root, "removed", "--selector", "all"]));
    assert_eq!(reason["total_hits"], 0);
    assert!(reason["items"].as_array().unwrap().is_empty());
}

#[test]
fn a_resume_token_from_another_store_is_refused() {
    let (temp, root_a) = initialized_store();
    let input = temp.path().join("alpha.ndjson");
    ingest(&root_a, &input, ALPHA_CORPUS);
    assert_ok(&run(&["index", &root_a]));
    let first = stdout_json(&run(&["search", &root_a, "alpha", "--rows", "1"]));
    let token = first["next"].as_str().expect("cursor").to_string();

    let root_b = temp.path().join("store-b");
    assert_ok(&run(&["init", path_str(&root_b)]));
    let root_b = path_str(&root_b).to_string();
    ingest(&root_b, &input, ALPHA_CORPUS);
    assert_ok(&run(&["index", &root_b]));

    let cross = run(&["search", &root_b, "alpha", "--after", &token]);
    assert_eq!(cross.status.code(), Some(1));
    assert!(cross.stdout.is_empty());

    let tampered = run(&["search", &root_a, "alpha", "--after", &format!("{token}==")]);
    assert_eq!(tampered.status.code(), Some(1));
    assert!(tampered.stdout.is_empty());
}

#[test]
fn search_and_index_validate_their_budgets_and_arguments() {
    let (temp, root) = initialized_store();
    let cut_path = temp.path().join("cut.json");
    let pin = run(&["pin", &root]);
    assert_ok(&pin);
    fs::write(&cut_path, &pin.stdout).expect("cut file");

    let oversized_text = "a".repeat(4097);
    let too_many_rows = "257".to_string();
    let too_many_bytes = (32 * 1024 * 1024 + 1).to_string();
    let too_many_examined = "1000001".to_string();
    let cases: Vec<Vec<&str>> = vec![
        vec!["search", &root, "a", "--rows", "0"],
        vec!["search", &root, "a", "--rows", &too_many_rows],
        vec!["search", &root, "a", "--bytes", "0"],
        vec!["search", &root, "a", "--bytes", &too_many_bytes],
        vec!["search", &root, "a", "--examined", "0"],
        vec!["search", &root, "a", "--examined", &too_many_examined],
        vec!["search", &root, "a", "--selector", "newest"],
        vec!["search", &root, "a", "--selector", "exact:1"],
        vec!["search", &root, ""],
        vec!["search", &root, &oversized_text],
        vec!["search", &root, "a", "b"],
        vec!["search", &root, "a", "--warp"],
        vec![
            "search",
            &root,
            "a",
            "--cut",
            path_str(&cut_path),
            "--at",
            "0",
        ],
        vec!["index", &root, "--limit", "0"],
        vec!["index", &root, "--rebuild", "--status"],
        vec!["index", &root, "--limit", "1", "--status"],
        vec!["index", &root, "--rows", "1"],
        vec!["index", &root, "extra"],
    ];
    for args in cases {
        let output = run(&args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "args {args:?} should be a usage error: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stdout.is_empty(), "no JSON on a usage error");
    }

    let empty_index = run(&["index", &root, "--pretty"]);
    assert_ok(&empty_index);
    let progress = stdout_json(&empty_index);
    assert_eq!(progress["complete"], true);

    let scanned = run(&["search", &root, "a", "--scan"]);
    assert_ok(&scanned);
    assert_eq!(stdout_json(&scanned)["path"], "scan");

    let pinned = stdout_json(&run(&["search", &root, "a", "--at", "0"]));
    assert_eq!(pinned["cut"]["sequence"], 0);
    let from_file = stdout_json(&run(&["search", &root, "a", "--cut", path_str(&cut_path)]));
    assert_eq!(from_file["cut"]["sequence"], 0);
    assert_eq!(from_file["items"], pinned["items"]);
}
