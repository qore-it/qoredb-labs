//! External tier coverage: strict flag validation, readiness, live movement of
//! sealed ranges, offline queries over an attached directory and self-contained
//! backup.

use crate::{harness::*, wire::*};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

fn cli(args: &[&str]) -> Value {
    stdout_json(&run_cli(args))
}

fn wait(client: &mut Client, request: Value, ready: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let state = client.ok(request.clone());
        if ready(&state) {
            return state;
        }
        assert!(Instant::now() < deadline, "unsettled {request}: {state}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn range_files(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .expect("read tier directory")
        .map(|entry| {
            entry
                .expect("tier entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| {
            name.strip_suffix(".qpk").is_some_and(|stem| {
                stem.len() == 64 && stem.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
        })
        .collect()
}

#[test]
fn invalid_tier_flags_are_rejected_before_open() {
    let temp = workspace();
    let socket = temp.path().join("invalid.sock");
    let socket = socket.to_str().unwrap();
    let directory = temp.path().join("tier");
    fs::create_dir(&directory).unwrap();
    let dir = directory.to_str().unwrap();
    let cases: &[&[&str]] = &[
        &["--tier-ms=25"],
        &["--tier-paused"],
        &["--tier-ms=25", "--tier-paused"],
        &["--tier-dir"],
        &["--tier-dir="],
        &["--tier-dir", dir, "--tier-ms=0"],
        &["--tier-dir", dir, "--tier-ms=60001"],
        &["--tier-dir", dir, "--tier-ms=quick"],
        &["--tier-dir", dir, "--tier-ms=50", "--tier-paused"],
        &["--tier-dir", dir, "--tier-dir", dir],
    ];
    for flags in cases {
        let mut args = vec!["serve", "missing", "--socket", socket];
        args.extend_from_slice(flags);
        let out = run_cli(&args);
        assert_eq!(out.status.code(), Some(2), "{flags:?}: {out:?}");
    }
    // Nothing is served, so the socket is never created.
    assert!(!Path::new(socket).exists());

    let root = temp.path().join("rejected-root");
    let root = root.to_str().unwrap();
    let refused: &[&[&str]] = &[
        &["init", root, "--tier-dir", dir],
        &["verify", "package", "--tier-dir", dir],
        &["restore", "package", "destination", "--tier-dir", dir],
        &["request", "--socket", socket, "--tier-dir", dir],
        &[
            "source-check",
            "input",
            "--max-bytes",
            "1",
            "--tier-dir",
            dir,
        ],
        &["screen", root, "--tier-dir", dir],
        &["status", root, "--tier", "--partitions"],
        &["status", root, "--tier", "--tier-ms=25"],
    ];
    for args in refused {
        assert_eq!(run_cli(args).status.code(), Some(2), "{args:?}");
    }
    assert!(!Path::new(root).exists());

    let help = run_cli(&["help", "serve"]);
    assert_success(&help, "help serve");
    let text = String::from_utf8(help.stdout).unwrap();
    for needle in ["--tier-dir", "--tier-ms", "--tier-paused", "sealed range"] {
        assert!(text.contains(needle), "serve help misses {needle}");
    }
    let status = String::from_utf8(run_cli(&["help", "status"]).stdout).unwrap();
    assert!(status.contains("--tier"), "{status}");
}

#[test]
fn readiness_reports_tier_options_or_null_and_a_pause_stops_movement() {
    let temp = workspace();
    let (root, _info) = init_store(&temp);
    let plain = temp.path().join("plain.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &plain));
    assert!(server.ready["tier"].is_null(), "{}", server.ready);
    let mut client = Client::connect(&plain).unwrap();
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    drop(client);
    let zeros = cli(&["status", root.to_str().unwrap(), "--tier"]);
    assert_eq!(zeros["head"], 0);
    assert_eq!(zeros["through"], 0, "{zeros}");
    assert_eq!(zeros["partitions"], 0, "{zeros}");
    assert_eq!(zeros["directory_bytes"], 0, "{zeros}");

    let directory = temp.path().join("tier");
    fs::create_dir(&directory).unwrap();
    let socket = temp.path().join("paused.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .partition(2, 0, 1)
            .tier(&directory, None, true),
    );
    assert_eq!(
        server.ready["tier"],
        json!({"interval_ms":25,"paused":true})
    );
    let mut client = Client::connect(&socket).unwrap();
    for i in 1..=6 {
        assert_eq!(
            client.ok(commit(&format!("paused-{i}"), vec![put("doc", "text")]))["sequence"],
            i
        );
    }
    wait(&mut client, json!({"op":"partitions"}), |state| {
        state["through"] == 6
    });
    let state = client.ok(json!({"op":"tier"}));
    assert_eq!(state["options"], server.ready["tier"], "{state}");
    assert_eq!(state["moved_transactions"].as_u64(), Some(0), "{state}");
    assert_eq!(state["pending"], false, "{state}");
    assert!(range_files(&directory).is_empty());
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    drop(client);
    assert!(range_files(&directory).is_empty());
}

#[test]
fn sealed_ranges_move_out_and_offline_commands_still_answer() {
    let temp = workspace();
    let (root, info) = init_store(&temp);
    let directory = temp.path().join("tier");
    fs::create_dir(&directory).unwrap();
    let socket = temp.path().join("tier.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .group(8)
            .partition(2, 0, 1)
            .tier(&directory, Some(5), false),
    );
    assert_eq!(
        server.ready["tier"],
        json!({"interval_ms":5,"paused":false})
    );
    let mut client = Client::connect(&socket).unwrap();
    for i in 1..=8u64 {
        let word = if i <= 4 { "alpha" } else { "beta" };
        let payload = format!("{word} document {i}");
        assert_eq!(
            client.ok(commit(
                &format!("tier-{i}"),
                vec![put_at(&format!("doc-{i}"), i as i64, &payload)]
            ))["sequence"],
            i
        );
    }
    wait(&mut client, json!({"op":"partitions"}), |state| {
        state["through"] == 8
    });
    let moved = wait(&mut client, json!({"op":"tier"}), |state| {
        state["pending"] == false && state["sealed_through"] == state["through"]
    });
    assert_eq!(moved["options"], server.ready["tier"], "{moved}");
    assert_eq!(moved["store_id"], info["store_id"]);
    assert_eq!(moved["head"], 8, "{moved}");
    assert_eq!(moved["through"], 8, "{moved}");
    assert_eq!(moved["sealed_through"], 8, "{moved}");
    assert_eq!(moved["sealed_partitions"], moved["partitions"], "{moved}");
    assert!(moved["moved_transactions"].as_u64().unwrap() > 0, "{moved}");
    assert!(moved["written_bytes"].as_u64().unwrap() > 0, "{moved}");
    assert!(moved["directory_bytes"].as_u64().unwrap() > 0, "{moved}");
    let ranges = moved["partitions"].as_u64().unwrap();
    assert!(ranges >= 1, "{moved}");
    assert_eq!(range_files(&directory).len(), ranges as usize);
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    drop(client);

    let root = root.to_str().unwrap();
    let dir = directory.to_str().unwrap();
    assert_success(&run_cli(&["index", root, "--tier-dir", dir]), "index");
    let hit = cli(&["search", root, "alpha", "--tier-dir", dir]);
    assert_eq!(hit["path"], "index", "{hit}");
    assert_eq!(hit["total_hits"], 4, "{hit}");
    let point = cli(&["point", root, "doc-1", "--tier-dir", dir]);
    assert_eq!(point["operation"]["payload"], json!("alpha document 1"));
    assert_eq!(point["id"]["transaction"], 1);
    let history = cli(&["history", root, "doc-8", "--envelope", "--tier-dir", dir]);
    assert_eq!(history["items"].as_array().unwrap().len(), 1, "{history}");

    assert_success(
        &run_cli(&["subscribe", root, "tier-consumer", "--tier-dir", dir]),
        "subscribe",
    );
    let polled = &[
        "poll",
        root,
        "tier-consumer",
        "--wait-ms",
        "10",
        "--tier-dir",
        dir,
    ];
    let delivery = cli(polled);
    assert_eq!(delivery["items"].as_array().unwrap().len(), 8, "{delivery}");
    let token = delivery["token"]
        .as_str()
        .expect("pending token")
        .to_string();
    let acked = cli(&["ack", root, "tier-consumer", &token, "--tier-dir", dir]);
    assert_eq!(acked["acknowledged"], 8);

    let request = temp.path().join("guard.json");
    fs::write(
        &request,
        concat!(
            "{\"request_id\":\"tier-guard\",\"conditions\":[{\"kind\":\"head\"}],",
            "\"mutations\":[{\"entity\":\"doc-9\",",
            "\"operation\":{\"kind\":\"put\",\"payload\":\"beta document 9\"}}]}"
        ),
    )
    .unwrap();
    let request = request.to_str().unwrap();
    let head = cli(&["status", root, "--tier-dir", dir])["head"]
        .as_u64()
        .expect("head");
    assert!(head >= 8, "{head}");
    let at = head.to_string();
    let guarded = run_cli(&["transact", root, request, "--at", &at, "--tier-dir", dir]);
    assert_success(&guarded, "guarded transact over external ranges");
    assert_eq!(stdout_json(&guarded)["status"], "committed");
    let final_head = head + 1;

    let durable = cli(&["status", root, "--tier", "--tier-dir", dir]);
    assert_eq!(durable["store_id"], info["store_id"]);
    assert_eq!(durable["head"], json!(final_head), "{durable}");
    assert_eq!(durable["sealed_through"], 8, "{durable}");
    assert!(durable["locator_bytes"].as_u64().is_some(), "{durable}");
    let missing = run_cli(&["status", root, "--tier"]);
    assert_eq!(
        missing.status.code(),
        Some(1),
        "external data without --tier-dir must be refused: {missing:?}"
    );

    let package = temp.path().join("package");
    let copy = temp.path().join("restored");
    let backup = &["backup", root, package.to_str().unwrap(), "--tier-dir", dir];
    assert_success(&run_cli(backup), "backup with external ranges");
    let restore = &["restore", package.to_str().unwrap(), copy.to_str().unwrap()];
    assert_success(&run_cli(restore), "restore");
    let copy = copy.to_str().unwrap();
    let restored = cli(&["status", copy]);
    assert_eq!(restored["store_id"], info["store_id"]);
    assert_eq!(
        restored["head"],
        json!(final_head),
        "package re-internalized archived ranges"
    );
    let restored_hit = cli(&["search", copy, "alpha"]);
    assert_eq!(restored_hit["items"].as_array().unwrap().len(), 4);
}
