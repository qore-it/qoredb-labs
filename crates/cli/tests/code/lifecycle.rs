//! Healthy code creation through `qoredb serve`, readiness reporting, the
//! status report, ordinary command attachment, a healthy restart and a
//! self-contained backup.

use std::fs;
use std::time::Duration;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::harness::*;
use crate::shards::*;
use crate::support::*;
use crate::wire::*;

fn stop(server: &mut Server, client: &mut Client) {
    assert!(graceful_shutdown(client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

#[test]
fn readiness_reports_the_code_flag_and_the_tier_policy_without_paths() {
    let temp = workspace();
    let (root, _info) = init_store(&temp);

    let plain_socket = temp.path().join("plain.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &plain_socket));
    assert_eq!(server.ready["tier"], Value::Null, "{}", server.ready);
    assert_eq!(server.ready["tier_pool"], json!(false), "{}", server.ready);
    assert_eq!(server.ready["tier_code"], json!(false), "{}", server.ready);
    let mut client = Client::connect(&plain_socket).expect("connect plain");
    stop(&mut server, &mut client);

    let code = code_root(&temp, "code");
    let socket = temp.path().join("paused.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket).tier_code(&code, None, true));
    assert_eq!(
        server.ready["tier"],
        json!({"interval_ms": 25, "paused": true}),
        "{}",
        server.ready
    );
    assert_eq!(server.ready["tier_pool"], json!(false), "{}", server.ready);
    assert_eq!(server.ready["tier_code"], json!(true), "{}", server.ready);
    let rendered = server.ready.to_string();
    assert!(
        !rendered.contains(path_of(&code)),
        "readiness line leaked the code path: {rendered}"
    );
    assert!(
        !rendered.contains("slot-0"),
        "readiness line leaked a slot path: {rendered}"
    );
    let mut client = Client::connect(&socket).expect("connect paused code");
    stop(&mut server, &mut client);

    let socket = temp.path().join("moving.sock");
    let mut server =
        Server::start(&ServeSpec::new(&root, &socket).tier_code(&code, Some(40), false));
    assert_eq!(
        server.ready["tier"],
        json!({"interval_ms": 40, "paused": false}),
        "{}",
        server.ready
    );
    assert_eq!(server.ready["tier_code"], json!(true), "{}", server.ready);
    let mut client = Client::connect(&socket).expect("connect moving code");
    stop(&mut server, &mut client);
}

#[test]
fn healthy_creation_keeps_four_shards_and_reports_them() {
    let temp = workspace();
    let seeded = seed_code(&temp, 6);
    assert!(
        seeded.external_ranges >= 2,
        "fixture needs several sealed ranges"
    );
    assert_four_shards(&seeded.code, seeded.external_ranges);

    let status = code_cli("status", &seeded.root, &seeded.code, &["--tier"]);
    assert_code_status(&status);
    assert_eq!(status["enabled"], json!(true), "{status}");
    assert_eq!(status["head"], json!(seeded.transactions), "{status}");
    assert_eq!(
        status["external_through"],
        json!(seeded.external_through),
        "{status}"
    );
    assert_eq!(
        status["external_ranges"],
        json!(seeded.external_ranges),
        "{status}"
    );
    assert_eq!(
        status["external_bytes"],
        json!(seeded.external_bytes),
        "{status}"
    );
    assert_eq!(status["available_mask"], json!(255), "{status}");
    assert_eq!(status["shards"], json!(4), "{status}");
    assert_all_counters_zero(&status);
    assert!(
        !status.to_string().contains(path_of(&seeded.code)),
        "the code report must not carry the code path: {status}"
    );

    let partitions = code_cli("status", &seeded.root, &seeded.code, &["--partitions"]);
    assert_eq!(
        partitions["through"],
        json!(seeded.transactions),
        "{partitions}"
    );
    let info = code_cli("status", &seeded.root, &seeded.code, &[]);
    assert_eq!(info["head"], json!(seeded.transactions), "{info}");
}

#[test]
fn every_ordinary_command_opens_the_code_pool() {
    let temp = workspace();
    let seeded = seed_code(&temp, 6);
    let (root, code) = (&seeded.root, &seeded.code);
    let head = seeded.transactions;

    let cut = code_cli("pin", root, code, &[]);
    assert_eq!(cut["sequence"], json!(head), "{cut}");
    assert_point_payloads(root, code, head);

    let history = code_run("history", root, code, &["code-doc-1"]);
    assert_success(&history, "history");
    let rows = stdout_lines(&history);
    assert_eq!(rows.len(), 1, "{rows:?}");

    let feed = code_run("feed", root, code, &["--rows", "256"]);
    assert_success(&feed, "feed");
    assert_eq!(stdout_lines(&feed).len() as u64, head);

    let range = code_run("range", root, code, &["--rows", "256"]);
    assert_success(&range, "range");
    assert_eq!(stdout_lines(&range).len() as u64, head);

    let audit = code_cli("audit", root, code, &["--rows", "256"]);
    assert_eq!(audit["transactions"], json!(head), "{audit}");

    assert_eq!(code_cli("index", root, code, &["--status"]), Value::Null);
    let search = code_cli("search", root, code, &["code", "--scan", "--rows", "8"]);
    assert!(search["items"].is_array(), "{search}");

    let fork = code_cli("fork", root, code, &["code-branch"]);
    assert_eq!(fork["name"], json!("code-branch"), "{fork}");
    let branches = code_cli("branches", root, code, &[]);
    assert!(
        branches.to_string().contains("code-branch"),
        "branches misses the fork: {branches}"
    );

    let subscription = code_cli("subscribe", root, code, &["code-sub"]);
    assert_eq!(subscription["name"], json!("code-sub"), "{subscription}");
    let described = code_cli("subscription", root, code, &["code-sub"]);
    assert_eq!(described["name"], json!("code-sub"), "{described}");
    let delivery = code_cli("poll", root, code, &["code-sub", "--rows", "2"]);
    let token = delivery["token"]
        .as_str()
        .unwrap_or_else(|| panic!("first delivery has no token: {delivery}"));
    let acked = code_cli("ack", root, code, &["code-sub", token]);
    assert_eq!(acked["name"], json!("code-sub"), "{acked}");
    let at_head = head.to_string();
    code_cli(
        "subscribe",
        root,
        code,
        &["code-late", "--after", at_head.as_str()],
    );
    let idle = code_cli("poll", root, code, &["code-late", "--wait-ms", "25"]);
    assert!(idle["token"].is_null(), "idle poll delivered: {idle}");

    let request = temp.path().join("transact.json");
    fs::write(
        &request,
        "{\"request_id\":\"code-transact\",\"conditions\":[],\"mutations\":[{\"entity\":\"tx-doc\",\"operation\":{\"kind\":\"put\",\"payload\":\"tx payload\"}}]}",
    )
    .expect("write transaction request");
    let at = head.to_string();
    let outcome = code_cli(
        "transact",
        root,
        code,
        &[path_of(&request), "--at", at.as_str()],
    );
    assert_eq!(outcome["status"], json!("committed"), "{outcome}");
    let retained = code_cli("outcome", root, code, &["code-transact"]);
    assert_eq!(retained["status"], json!("committed"), "{retained}");

    let ingest = temp.path().join("ingest.ndjson");
    fs::write(
        &ingest,
        "{\"request_id\":\"code-ingest\",\"mutations\":[{\"entity\":\"ingest-doc\",\"operation\":{\"kind\":\"put\",\"payload\":\"ingested\"}}]}\n",
    )
    .expect("write ingest input");
    let summary = code_cli("ingest", root, code, &[path_of(&ingest)]);
    assert_eq!(summary["committed"], json!(1), "{summary}");

    let source = temp.path().join("import-src");
    fs::create_dir(&source).expect("import source");
    let body = "{\"mutations\":[{\"entity\":\"import-doc\",\"operation\":{\"kind\":\"put\",\"payload\":\"imported\"}}]}\n";
    fs::write(source.join("c0.ndjson"), body).expect("import chunk");
    let digest: String = Sha256::digest(body.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let manifest = source.join("manifest.json");
    fs::write(
        &manifest,
        format!(
            "{{\"schema\":\"qoredb.import/v1\",\"namespace\":\"code-import\",\"chunks\":[{{\"file\":\"c0.ndjson\",\"bytes\":{},\"sha256\":\"{digest}\"}}]}}",
            body.len()
        ),
    )
    .expect("write manifest");
    let cursor = temp.path().join("import-cursor");
    let imported = code_cli(
        "import",
        root,
        code,
        &[path_of(&manifest), path_of(&cursor), "--start"],
    );
    assert_eq!(imported["done"], json!(true), "{imported}");
    assert_eq!(imported["progress"]["committed"], json!(1), "{imported}");

    let recovered = code_cli("recover", root, code, &[]);
    assert!(recovered["info"].is_object(), "{recovered}");
    assert_eq!(recovered["full_audit"], json!(false), "{recovered}");
}

#[test]
fn requests_report_code_counters_zero_after_bind_and_without_a_pool() {
    let temp = workspace();
    let (root, _info) = init_store(&temp);
    let socket = temp.path().join("plain.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket));
    let mut client = Client::connect(&socket).expect("connect plain");
    let state = client.ok(json!({"op": "tier_code"}));
    assert_code_status(&state);
    assert_eq!(state["enabled"], json!(false), "no code pool: {state}");
    assert_eq!(state["shards"], json!(0), "{state}");
    assert_all_counters_zero(&state);
    stop(&mut server, &mut client);

    let seeded_temp = workspace();
    let seeded = seed_code(&seeded_temp, 4);
    let socket = temp.path().join("bound.sock");
    let mut server =
        Server::start(&ServeSpec::new(&seeded.root, &socket).tier_code(&seeded.code, None, true));
    let mut client = Client::connect(&socket).expect("connect bound code");
    let state = client.ok(json!({"op": "tier_code"}));
    assert_code_status(&state);
    assert_eq!(state["enabled"], json!(true), "{state}");
    assert_eq!(state["available_mask"], json!(255), "{state}");
    assert_eq!(state["shards"], json!(4), "{state}");
    assert_all_counters_zero(&state);
    assert!(
        !state.to_string().contains(path_of(&seeded.code)),
        "the live report must not carry the code path: {state}"
    );

    let document = temp.path().join("tier_code.json");
    fs::write(&document, "{\"op\":\"tier_code\"}").expect("write request document");
    let requested = cli(&["request", "--socket", path_of(&socket), path_of(&document)]);
    assert_eq!(requested["enabled"], json!(true), "{requested}");
    assert_all_counters_zero(&requested);

    let cut = client.ok(json!({"op": "pin", "branch": "main"}));
    let point = client.ok(json!({
        "op": "point",
        "cut": cut,
        "entity": "code-doc-1",
        "selector": "latest",
    }));
    assert_eq!(
        point["operation"]["payload"],
        json!("code document 1"),
        "{point}"
    );
    stop(&mut server, &mut client);
}
