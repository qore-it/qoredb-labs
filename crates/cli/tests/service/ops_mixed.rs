//! Small deterministic contract fixture for production OPS-002 through OPS-004:
//! persistent v1 commits, full outcomes and retries, pinned pair/feed reads,
//! selective ranked scans triggering automatic text backfill, and a text index
//! prebuilt on an empty store before serving.

use crate::harness::*;
use crate::wire::*;

use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const PAIR_PREFIX: &str = "orders/0/0000/";
const EPOCH: i64 = 1_700_000_000;

fn entity(ordinal: usize) -> &'static str {
    match ordinal {
        0 => "orders/0/0000/a",
        1 => "orders/0/0000/b",
        _ => panic!("ordinal {ordinal}"),
    }
}

fn marker(tx: u64) -> String {
    format!("ticket0r{tx}")
}

fn event_time(tx: u64) -> i64 {
    EPOCH + tx as i64
}

fn payload(tx: u64, ordinal: usize) -> String {
    let tag = marker(tx);
    match ordinal {
        0 => format!("{tag} {tag} reserved pad{tx:02}s"),
        1 => format!("{tag} pad{tx:02}b"),
        _ => panic!("ordinal {ordinal}"),
    }
}

fn request_id(tx: u64) -> String {
    format!("mixed/0/{tx}")
}

fn request_for(tx: u64) -> Value {
    let time = event_time(tx);
    commit_request(
        &request_id(tx),
        vec![
            put_at(entity(0), time, &payload(tx, 0)),
            put_at(entity(1), time, &payload(tx, 1)),
        ],
    )
}

fn expected_receipt(store_id: &Value, tx: u64) -> Value {
    json!({"store_id": store_id.clone(), "sequence": tx, "events": 2})
}

fn expected_outcome(store_id: &Value, tx: u64) -> Value {
    json!({
        "store_id": store_id.clone(),
        "request_id": request_id(tx),
        "base": null,
        "checked_through": tx - 1,
        "status": "committed",
        "sequence": tx,
        "events": 2,
        "conflict": null
    })
}

fn expected_version(store_id: &Value, tx: u64, ordinal: usize) -> Value {
    let predecessor = if tx > 1 {
        json!({"transaction": tx - 1, "ordinal": ordinal})
    } else {
        Value::Null
    };
    let origin = if tx > 1 { json!("main") } else { Value::Null };
    json!({
        "origin": "main",
        "origin_id": store_id.clone(),
        "predecessor_origin": origin,
        "prior_live_origin": null,
        "id": {"transaction": tx, "ordinal": ordinal},
        "entity": entity(ordinal),
        "event_time": event_time(tx),
        "predecessor": predecessor,
        "prior_live": null,
        "operation": {"kind": "put", "payload": payload(tx, ordinal)}
    })
}

fn expected_transaction(store_id: &Value, tx: u64) -> Value {
    json!({
        "store_id": store_id.clone(),
        "origin": "main",
        "origin_id": store_id.clone(),
        "order": {"main": tx, "serial": 0},
        "sequence": tx,
        "request_id": request_id(tx),
        "events": [
            expected_version(store_id, tx, 0),
            expected_version(store_id, tx, 1)
        ]
    })
}

fn commit_tx(client: &mut Client, store_id: &Value, tx: u64) -> Value {
    let request = request_for(tx);
    let receipt = client.ok(json!({"op": "commit", "request": request}));
    assert_eq!(
        receipt,
        expected_receipt(store_id, tx),
        "commit receipt for tx {tx}"
    );
    assert_eq!(
        client.ok(json!({"op": "outcome", "id": request_id(tx)})),
        expected_outcome(store_id, tx),
        "full unconditional outcome for tx {tx}"
    );
    receipt
}

fn retry_tx(client: &mut Client, store_id: &Value, tx: u64, receipt: &Value) {
    let replay = client.ok(json!({"op": "commit", "request": request_for(tx)}));
    assert_eq!(&replay, receipt, "exact retry receipt for tx {tx}");
    assert_eq!(
        client.ok(json!({"op": "outcome", "id": request_id(tx)})),
        expected_outcome(store_id, tx),
        "retry keeps the full unconditional outcome for tx {tx}"
    );
}

fn assert_ranked(
    client: &mut Client,
    store_id: &Value,
    cut: &Value,
    at: u64,
    version_tx: u64,
    path: &str,
) -> Value {
    let page = client.ok(json!({
        "op": "search",
        "cut": cut,
        "text": marker(version_tx),
        "options": {"selector": "all", "rows": 3}
    }));
    assert_eq!(&page["cut"], cut, "search cut");
    assert_eq!(page["branch"], "main");
    assert_eq!(page["selector"], "all");
    assert_eq!(page["terms"], json!([marker(version_tx)]));
    assert_eq!(page["path"], path, "search path at cut {at}");
    assert_eq!(page["documents"], json!(2 * at));
    assert_eq!(page["tokens"], json!(6 * at));
    assert_eq!(page["total_hits"], 2);
    assert!(page["next"].is_null());
    let items = page["items"].as_array().expect("search items");
    assert_eq!(items.len(), 2);
    for (ordinal, (numerator, denominator)) in [(48u64, 78u64), (24, 42)].into_iter().enumerate() {
        assert_eq!(
            items[ordinal]["version"],
            expected_version(store_id, version_tx, ordinal),
            "full ranked version {ordinal} for tx {version_tx}"
        );
        assert_eq!(
            items[ordinal]["score"],
            json!({
                "numerator": numerator * at,
                "denominator": denominator * at
            }),
            "exact score {ordinal} for 4/2-token documents at cut {at}"
        );
    }
    page
}

fn maintenance_status(client: &mut Client) -> Value {
    client.ok(json!({"op": "maintenance"}))
}

fn wait_text_complete(client: &mut Client, head: u64, versions: u64, timeout: Duration) -> Value {
    let deadline = Instant::now() + timeout;
    loop {
        let status = maintenance_status(client);
        if status["head"] == json!(head)
            && status["text"]["through"] == json!(head)
            && status["text"]["complete"] == json!(true)
            && status["text_pending"] == json!(false)
        {
            assert_eq!(status["text"]["versions"], json!(versions));
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "text maintenance did not complete through {head} within {timeout:?}: {status}"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn ops_002_mixed_contract_replays_reads_and_auto_index() {
    let temp = workspace();
    let (root, initial) = init_store(&temp);
    let store_id = initial["store_id"].clone();
    let socket = temp.path().join("mixed.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket).maintenance("auto"));
    assert_eq!(
        server.ready["maintenance"],
        json!({"mode": "auto", "rows": 8, "interval_ms": 25})
    );

    let mut client = Client::connect(&socket).expect("connect");
    assert_eq!(client.ok(info_request()), initial);

    let first_receipt = commit_tx(&mut client, &store_id, 1);
    for tx in 2..=16 {
        commit_tx(&mut client, &store_id, tx);
    }
    let info = client.ok(info_request());
    assert_eq!(info["head"], 16);
    assert_eq!(info["events"], 32);

    retry_tx(&mut client, &store_id, 1, &first_receipt);
    let info = client.ok(info_request());
    assert_eq!(info["head"], 16, "retry adds no positions");
    assert_eq!(info["events"], 32, "retry adds no events");

    let cut16 = client.ok(json!({"op": "pin", "branch": "main", "at": 16}));
    assert_eq!(
        cut16,
        json!({
            "store_id": store_id.clone(),
            "branch": "main",
            "branch_id": store_id.clone(),
            "sequence": 16
        })
    );
    let status = maintenance_status(&mut client);
    assert_eq!(status["head"], 16);
    assert!(
        status["text"].is_null(),
        "no text index before demand: {status}"
    );
    assert_eq!(status["selective_scans"], 0);

    assert_ranked(&mut client, &store_id, &cut16, 16, 14, "scan");
    assert_ranked(&mut client, &store_id, &cut16, 16, 15, "scan");
    let scan16 = assert_ranked(&mut client, &store_id, &cut16, 16, 16, "scan");

    let status = maintenance_status(&mut client);
    assert_eq!(status["selective_scans"], 3);
    assert!(
        status["selective_scan_bytes"]
            .as_u64()
            .is_some_and(|bytes| bytes > 0),
        "qualifying scans record decoded bytes: {status}"
    );
    let status = wait_text_complete(&mut client, 16, 32, Duration::from_secs(30));
    assert_eq!(status["selective_scans"], 3);

    commit_tx(&mut client, &store_id, 17);
    let receipt18 = commit_tx(&mut client, &store_id, 18);
    retry_tx(&mut client, &store_id, 18, &receipt18);
    let info = client.ok(info_request());
    assert_eq!(info["head"], 18);
    assert_eq!(info["events"], 36);

    let status = maintenance_status(&mut client);
    assert_eq!(status["head"], 18);
    assert_eq!(status["text"]["through"], 18);
    assert_eq!(status["text"]["complete"], true);
    assert_eq!(status["text"]["versions"], 36);
    assert_eq!(status["text_pending"], false);
    assert_eq!(
        status["selective_scans"], 3,
        "once caught up, writes do not need more selective demand"
    );

    let head18 = client.ok(json!({"op": "pin", "branch": "main"}));
    assert_eq!(head18["sequence"], 18);
    for ordinal in 0..=1 {
        assert_eq!(
            client.ok(json!({
                "op": "point", "cut": head18,
                "entity": entity(ordinal), "selector": "latest"
            })),
            expected_version(&store_id, 18, ordinal),
            "latest head pair changed at ordinal {ordinal}"
        );
        assert_eq!(
            client.ok(json!({
                "op": "point", "cut": cut16,
                "entity": entity(ordinal), "selector": "latest"
            })),
            expected_version(&store_id, 16, ordinal),
            "historical pinned version at ordinal {ordinal}"
        );
    }

    let range = client.ok(json!({
        "op": "range", "cut": cut16,
        "query": {"prefix": PAIR_PREFIX}, "limits": {"rows": 3}
    }));
    assert_eq!(&range["cut"], &cut16);
    assert_eq!(range["selector"], "latest");
    assert_eq!(range["kind"], "live");
    assert!(range["next"].is_null());
    assert_eq!(
        range["items"],
        json!([
            expected_version(&store_id, 16, 0),
            expected_version(&store_id, 16, 1)
        ]),
        "paired prefix returns both full historical versions"
    );

    let feed = client.ok(json!({
        "op": "feed", "cut": cut16, "after": 15, "limits": {"rows": 1}
    }));
    assert_eq!(&feed["cut"], &cut16);
    assert!(feed["next"].is_null());
    assert_eq!(
        feed["items"],
        json!([expected_transaction(&store_id, 16)]),
        "single historical feed page carries the paired full versions"
    );

    let indexed = assert_ranked(&mut client, &store_id, &cut16, 16, 16, "index");
    for field in [
        "cut",
        "branch",
        "selector",
        "terms",
        "documents",
        "tokens",
        "total_hits",
        "items",
        "next",
    ] {
        assert_eq!(
            indexed[field], scan16[field],
            "historical ranked field {field} stays the same after writes and indexing"
        );
    }
    assert_ranked(&mut client, &store_id, &head18, 18, 18, "index");

    let stats = client.ok(json!({"op": "commit_stats"}));
    assert_eq!(stats["group_size"], 1);
    assert_eq!(stats["requests"], 20);
    assert_eq!(stats["positions"], 18);
    assert_eq!(stats["replays"], 2);
    assert_eq!(stats["rejected"], 0);
    assert_eq!(stats["failed"], 0);
    assert_eq!(stats["shared_commits"], 0);
    assert_eq!(stats["shared_positions"], 0);

    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    let final_info = status_store(&root);
    assert_eq!(final_info["head"], 18);
    assert_eq!(final_info["events"], 36);
}

#[test]
fn ops_004_prebuilt_empty_index_answers_without_adaptive_scans() {
    let temp = workspace();
    let (root, initial) = init_store(&temp);
    let store_id = initial["store_id"].clone();
    let root_text = root.to_str().expect("utf-8 root");

    let before = run_cli(&["index", root_text, "--status", "--cache-bytes", "536870912"]);
    assert_success(&before, "check fresh index");
    assert_eq!(stdout_json(&before), Value::Null);
    let built = run_cli(&["index", root_text, "--cache-bytes", "536870912"]);
    assert_success(&built, "index empty store");
    let checked = run_cli(&["index", root_text, "--status"]);
    assert_success(&checked, "check empty index");
    assert_eq!(stdout_json(&checked), stdout_json(&built));
    assert_eq!(
        stdout_json(&built),
        json!({
            "through": 0, "head": 0, "complete": true,
            "versions": 0, "postings": 0, "buckets": 0
        })
    );

    let socket = temp.path().join("prebuilt.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket).maintenance("auto"));
    assert_eq!(
        server.ready["maintenance"],
        json!({"mode": "auto", "rows": 8, "interval_ms": 25})
    );
    let mut client = Client::connect(&socket).expect("connect");
    let status = maintenance_status(&mut client);
    assert_eq!(status["head"], 0);
    assert_eq!(status["text"]["through"], 0);
    assert_eq!(status["text"]["head"], 0);
    assert_eq!(status["text"]["complete"], true);
    assert_eq!(status["text"]["versions"], 0);
    assert_eq!(status["text_pending"], false);
    assert_eq!(status["selective_scans"], 0);

    for tx in 1..=3 {
        commit_tx(&mut client, &store_id, tx);
    }
    let status = maintenance_status(&mut client);
    assert_eq!(status["head"], 3);
    assert_eq!(status["text"]["through"], 3);
    assert_eq!(status["text"]["complete"], true);
    assert_eq!(status["text"]["versions"], 6);
    assert_eq!(status["text_pending"], false);
    assert_eq!(status["text_batches"], 0);
    assert_eq!(
        status["selective_scans"], 0,
        "prebuilt index needs no adaptive admission"
    );

    let cut1 = client.ok(json!({"op": "pin", "branch": "main", "at": 1}));
    assert_ranked(&mut client, &store_id, &cut1, 1, 1, "index");
    let head3 = client.ok(json!({"op": "pin", "branch": "main"}));
    assert_ranked(&mut client, &store_id, &head3, 3, 3, "index");
    let stale = client.ok(json!({
        "op": "search", "cut": head3, "text": marker(1),
        "options": {"selector": "latest", "rows": 3}
    }));
    assert_eq!(stale["path"], "index");
    assert_eq!(stale["documents"], 2);
    assert_eq!(stale["tokens"], 6);
    assert_eq!(stale["total_hits"], 0);
    assert!(stale["items"].as_array().expect("items").is_empty());
    assert_eq!(maintenance_status(&mut client)["selective_scans"], 0);

    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    let final_status = run_cli(&["index", root_text, "--status"]);
    assert_success(&final_status, "index --status after service");
    let progress = stdout_json(&final_status);
    assert_eq!(progress["head"], 3);
    assert_eq!(progress["through"], 3);
    assert_eq!(progress["complete"], true);
    assert_eq!(progress["versions"], 6);
}

#[test]
fn ops_003_uncovered_cut_refuses_partial_ranking_until_backfill() {
    let temp = workspace();
    let (root, initial) = init_store(&temp);
    let socket = temp.path().join("backlog.sock");
    // Keep the boundary deterministic: only the explicit offline calls advance coverage.
    let spec = ServeSpec::new(&root, &socket).maintenance("off");
    let mut server = Server::start(&spec);
    let mut c = Client::connect(&socket).unwrap();
    for tx in 1..=16 {
        commit_tx(&mut c, &initial["store_id"], tx);
    }
    let cut = c.ok(json!({"op":"pin","branch":"main","at":16}));
    let search = json!({"op":"search","text":marker(1),"cut":cut,
        "options":{"selector":"all","rows":3,"examined":31}});
    assert!(graceful_shutdown(&mut c));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    let path = root.to_str().unwrap();
    let partial = run_cli(&["index", path, "--limit", "8"]);
    assert_success(&partial, "index only the first eight transactions");
    assert_eq!(stdout_json(&partial)["through"], 8);

    let mut server = Server::start(&spec);
    let mut c = Client::connect(&socket).unwrap();
    let (code, message) = c.error(search.clone());
    assert_eq!(code, "limit");
    assert!(
        message.contains("search exceeds examined budget"),
        "{message}"
    );
    let scan = assert_ranked(&mut c, &initial["store_id"], &cut, 16, 1, "scan");
    assert!(graceful_shutdown(&mut c));
    assert!(server.wait_exit(Duration::from_secs(10)).success());

    let complete = run_cli(&["index", path]);
    assert_success(&complete, "finish backfill");
    assert_eq!(stdout_json(&complete)["through"], 16);
    let mut server = Server::start(&spec);
    let mut c = Client::connect(&socket).unwrap();
    let indexed = c.ok(search);
    assert_eq!(indexed["path"], "index");
    for field in ["cut", "items", "total_hits", "tokens", "documents", "next"] {
        assert_eq!(indexed[field], scan[field], "mismatched {field}");
    }
    assert!(graceful_shutdown(&mut c));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}
