//! Healthy pool creation through `qoredb serve`, readiness reporting, the
//! status report, ordinary command attachment, and a self-contained backup.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::harness::*;
use crate::support::*;
use crate::wire::*;

fn stop(server: &mut Server, client: &mut Client) {
    assert!(graceful_shutdown(client));
    assert!(
        server
            .wait_exit(std::time::Duration::from_secs(10))
            .success()
    );
}

#[test]
fn readiness_reports_the_pool_flag_and_the_tier_policy_without_paths() {
    let temp = workspace();
    let (root, _info) = init_store(&temp);

    let plain_socket = temp.path().join("plain.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &plain_socket));
    assert_eq!(server.ready["tier"], Value::Null, "{}", server.ready);
    assert_eq!(server.ready["tier_pool"], json!(false), "{}", server.ready);
    let mut client = Client::connect(&plain_socket).expect("connect plain");
    stop(&mut server, &mut client);

    let pool = slot_pool(&temp, "pool");
    let socket = temp.path().join("paused.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket).tier_pool(&pool, None, true));
    assert_eq!(
        server.ready["tier"],
        json!({"interval_ms": 25, "paused": true}),
        "{}",
        server.ready
    );
    assert_eq!(server.ready["tier_pool"], json!(true), "{}", server.ready);
    let rendered = server.ready.to_string();
    assert!(
        !rendered.contains(path_of(&pool)),
        "readiness line leaked the pool path: {rendered}"
    );
    assert!(
        !rendered.contains("slot-0"),
        "readiness line leaked a slot path: {rendered}"
    );
    let mut client = Client::connect(&socket).expect("connect paused pool");
    stop(&mut server, &mut client);

    let socket = temp.path().join("moving.sock");
    let mut server =
        Server::start(&ServeSpec::new(&root, &socket).tier_pool(&pool, Some(40), false));
    assert_eq!(
        server.ready["tier"],
        json!({"interval_ms": 40, "paused": false}),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).expect("connect moving pool");
    stop(&mut server, &mut client);
}

#[test]
fn healthy_creation_keeps_three_copies_and_reports_three_enabled_replicas() {
    let temp = workspace();
    let seeded = seed_pool(&temp, 6);
    assert!(
        seeded.external_ranges >= 2,
        "fixture needs several sealed ranges"
    );
    assert_three_copies(&seeded.pool, seeded.external_ranges);
    let slots = nonempty_slots(&seeded.pool);
    assert!(
        slots.len() >= 2,
        "three copies must not all land in one slot: {slots:?}"
    );

    let status = pool_cli("status", &seeded.root, &seeded.pool, &["--tier"]);
    assert_pool_status(&status);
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
    assert_eq!(
        enabled_replicas(&status["replicas"]),
        3,
        "a sealed range keeps three replicas: {status}"
    );
    assert_all_counters_zero(&status);
    assert!(
        !status.to_string().contains(path_of(&seeded.pool)),
        "the pool report must not carry the pool path: {status}"
    );

    let partitions = pool_cli("status", &seeded.root, &seeded.pool, &["--partitions"]);
    assert_eq!(
        partitions["through"],
        json!(seeded.transactions),
        "{partitions}"
    );
    let info = pool_cli("status", &seeded.root, &seeded.pool, &[]);
    assert_eq!(info["head"], json!(seeded.transactions), "{info}");
}

#[test]
fn every_ordinary_command_opens_the_pool() {
    let temp = workspace();
    let seeded = seed_pool(&temp, 6);
    let (root, pool) = (&seeded.root, &seeded.pool);
    let head = seeded.transactions;

    let cut = pool_cli("pin", root, pool, &[]);
    assert_eq!(cut["sequence"], json!(head), "{cut}");
    assert_point_payloads(root, pool, head);

    let history = pool_run("history", root, pool, &["pool-doc-1"]);
    assert_success(&history, "history");
    let rows = stdout_lines(&history);
    assert_eq!(rows.len(), 1, "{rows:?}");

    let feed = pool_run("feed", root, pool, &["--rows", "256"]);
    assert_success(&feed, "feed");
    assert_eq!(stdout_lines(&feed).len() as u64, head);

    let range = pool_run("range", root, pool, &["--rows", "256"]);
    assert_success(&range, "range");
    assert_eq!(stdout_lines(&range).len() as u64, head);

    let audit = pool_cli("audit", root, pool, &["--rows", "256"]);
    assert_eq!(audit["transactions"], json!(head), "{audit}");

    assert_eq!(pool_cli("index", root, pool, &["--status"]), Value::Null);
    let search = pool_cli("search", root, pool, &["pool", "--scan", "--rows", "8"]);
    assert!(search["items"].is_array(), "{search}");

    let fork = pool_cli("fork", root, pool, &["pool-branch"]);
    assert_eq!(fork["name"], json!("pool-branch"), "{fork}");
    let branches = pool_cli("branches", root, pool, &[]);
    assert!(
        branches.to_string().contains("pool-branch"),
        "branches misses the fork: {branches}"
    );

    let subscription = pool_cli("subscribe", root, pool, &["pool-sub"]);
    assert_eq!(subscription["name"], json!("pool-sub"), "{subscription}");
    let described = pool_cli("subscription", root, pool, &["pool-sub"]);
    assert_eq!(described["name"], json!("pool-sub"), "{described}");
    let delivery = pool_cli("poll", root, pool, &["pool-sub", "--rows", "2"]);
    let token = delivery["token"]
        .as_str()
        .unwrap_or_else(|| panic!("first delivery has no token: {delivery}"));
    let acked = pool_cli("ack", root, pool, &["pool-sub", token]);
    assert_eq!(acked["name"], json!("pool-sub"), "{acked}");
    let at_head = head.to_string();
    pool_cli(
        "subscribe",
        root,
        pool,
        &["pool-late", "--after", at_head.as_str()],
    );
    let idle = pool_cli("poll", root, pool, &["pool-late", "--wait-ms", "25"]);
    assert!(idle["token"].is_null(), "idle poll delivered: {idle}");

    let request = temp.path().join("transact.json");
    fs::write(
        &request,
        "{\"request_id\":\"pool-transact\",\"conditions\":[],\"mutations\":[{\"entity\":\"tx-doc\",\"operation\":{\"kind\":\"put\",\"payload\":\"tx payload\"}}]}",
    )
    .expect("write transaction request");
    let at = head.to_string();
    let outcome = pool_cli(
        "transact",
        root,
        pool,
        &[path_of(&request), "--at", at.as_str()],
    );
    assert_eq!(outcome["status"], json!("committed"), "{outcome}");
    let retained = pool_cli("outcome", root, pool, &["pool-transact"]);
    assert_eq!(retained["status"], json!("committed"), "{retained}");

    let ingest = temp.path().join("ingest.ndjson");
    fs::write(
        &ingest,
        "{\"request_id\":\"pool-ingest\",\"mutations\":[{\"entity\":\"ingest-doc\",\"operation\":{\"kind\":\"put\",\"payload\":\"ingested\"}}]}\n",
    )
    .expect("write ingest input");
    let summary = pool_cli("ingest", root, pool, &[path_of(&ingest)]);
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
            "{{\"schema\":\"qoredb.import/v1\",\"namespace\":\"pool-import\",\"chunks\":[{{\"file\":\"c0.ndjson\",\"bytes\":{},\"sha256\":\"{digest}\"}}]}}",
            body.len()
        ),
    )
    .expect("write manifest");
    let cursor = temp.path().join("import-cursor");
    let imported = pool_cli(
        "import",
        root,
        pool,
        &[path_of(&manifest), path_of(&cursor), "--start"],
    );
    assert_eq!(imported["done"], json!(true), "{imported}");
    assert_eq!(imported["progress"]["committed"], json!(1), "{imported}");

    let recovered = pool_cli("recover", root, pool, &[]);
    assert!(recovered["info"].is_object(), "{recovered}");
    assert_eq!(recovered["full_audit"], json!(false), "{recovered}");
}

fn describe(pool: &Path) -> Vec<(String, u64)> {
    pool_files(pool)
        .into_iter()
        .map(|file| {
            let name = file
                .strip_prefix(pool)
                .unwrap_or(&file)
                .to_string_lossy()
                .into_owned();
            let length = fs::metadata(&file).expect("stat pool file").len();
            (name, length)
        })
        .collect()
}

#[test]
fn requests_report_pool_counters_zero_after_bind_and_without_a_pool() {
    let temp = workspace();
    let (root, _info) = init_store(&temp);
    let socket = temp.path().join("plain.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket));
    let mut client = Client::connect(&socket).expect("connect plain");
    let state = client.ok(json!({"op": "tier_pool"}));
    assert_pool_status(&state);
    assert_eq!(
        state["enabled"],
        json!(false),
        "no pool is attached: {state}"
    );
    assert_all_counters_zero(&state);
    stop(&mut server, &mut client);

    let seeded_temp = workspace();
    let seeded = seed_pool(&seeded_temp, 4);
    let socket = temp.path().join("bound.sock");
    let mut server =
        Server::start(&ServeSpec::new(&seeded.root, &socket).tier_pool(&seeded.pool, None, true));
    let mut client = Client::connect(&socket).expect("connect bound pool");
    let state = client.ok(json!({"op": "tier_pool"}));
    assert_pool_status(&state);
    assert_eq!(state["enabled"], json!(true), "{state}");
    assert_eq!(state["available_mask"], json!(255), "{state}");
    assert_all_counters_zero(&state);
    assert!(
        !state.to_string().contains(path_of(&seeded.pool)),
        "the live report must not carry the pool path: {state}"
    );

    let document = temp.path().join("tier_pool.json");
    fs::write(&document, "{\"op\":\"tier_pool\"}").expect("write request document");
    let requested = cli(&["request", "--socket", path_of(&socket), path_of(&document)]);
    assert_eq!(requested["enabled"], json!(true), "{requested}");
    assert_all_counters_zero(&requested);

    let cut = client.ok(json!({"op": "pin", "branch": "main"}));
    let point = client.ok(json!({
        "op": "point",
        "cut": cut,
        "entity": "pool-doc-1",
        "selector": "latest",
    }));
    assert_eq!(
        point["operation"]["payload"],
        json!("pool document 1"),
        "{point}"
    );
    stop(&mut server, &mut client);
}

#[test]
fn pool_serve_echoes_the_tier_read_mode() {
    let temp = workspace();
    let seeded = seed_pool(&temp, 4);
    for mode in ["whole", "frame", "auto"] {
        let socket = temp.path().join(format!("read-{mode}.sock"));
        let mut server = Server::start(
            &ServeSpec::new(&seeded.root, &socket)
                .tier_pool(&seeded.pool, None, true)
                .tier_read(mode),
        );
        assert_eq!(server.ready["tier_read"], json!(mode), "{}", server.ready);
        assert_eq!(server.ready["tier_pool"], json!(true), "{}", server.ready);
        let mut client = Client::connect(&socket).expect("connect read mode");
        let cut = client.ok(json!({"op": "pin", "branch": "main"}));
        let point = client.ok(json!({
            "op": "point",
            "cut": cut,
            "entity": "pool-doc-2",
            "selector": "latest",
        }));
        assert_eq!(
            point["operation"]["payload"],
            json!("pool document 2"),
            "{mode}: {point}"
        );
        stop(&mut server, &mut client);
    }
}

#[test]
fn a_pool_store_is_not_a_strict_tier_directory() {
    let temp = workspace();
    let seeded = seed_pool(&temp, 4);
    let output = run_cli(&[
        "status",
        path_of(&seeded.root),
        "--tier",
        "--tier-dir",
        path_of(&seeded.pool),
    ]);
    assert!(
        !output.status.success(),
        "the strict single directory must not accept a pool root: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn a_bounded_poll_recognizes_the_store_lock_instead_of_a_refusal() {
    let temp = workspace();
    let seeded = seed_pool(&temp, 4);
    pool_cli("subscribe", &seeded.root, &seeded.pool, &["pool-sub"]);
    let socket = temp.path().join("locked.sock");
    let mut server =
        Server::start(&ServeSpec::new(&seeded.root, &socket).tier_pool(&seeded.pool, None, true));
    let output = pool_run(
        "poll",
        &seeded.root,
        &seeded.pool,
        &["pool-sub", "--wait-ms", "50"],
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("store is busy"),
        "the held lock was reported as something else: {stderr}"
    );
    let mut client = Client::connect(&socket).expect("connect locked pool");
    stop(&mut server, &mut client);
}

#[test]
fn backup_pool_is_self_contained_and_restores_without_the_pool() {
    let temp = workspace();
    let seeded = seed_pool(&temp, 4);
    let before = describe(&seeded.pool);

    let package = temp.path().join("package");
    let report = pool_cli("backup", &seeded.root, &seeded.pool, &[path_of(&package)]);
    assert!(report.is_object(), "{report}");
    assert_eq!(describe(&seeded.pool), before, "backup mutated the pool");

    let verified = cli(&["verify", path_of(&package)]);
    assert!(verified.is_object(), "{verified}");
    let restored = temp.path().join("restored");
    let restored_report = cli(&["restore", path_of(&package), path_of(&restored)]);
    assert!(restored_report.is_object(), "{restored_report}");
    let info = cli(&["status", path_of(&restored)]);
    assert_eq!(info["head"], json!(4), "{info}");
    let document = cli(&["point", path_of(&restored), "pool-doc-1"]);
    assert_eq!(
        document["operation"]["payload"],
        json!("pool document 1"),
        "{document}"
    );
}
