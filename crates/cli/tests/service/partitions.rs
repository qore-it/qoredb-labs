use crate::{harness::*, wire::*};
use serde_json::{Value, json};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

fn status(root: &Path) -> Value {
    let out = run_cli(&["status", root.to_str().unwrap(), "--partitions"]);
    assert_success(&out, "status --partitions");
    stdout_json(&out)
}

fn wait(client: &mut Client, through: u64) -> Value {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let state = client.ok(json!({"op":"partitions"}));
        if state["through"] == through {
            return state;
        }
        assert!(
            Instant::now() < deadline && state["pending"] == true,
            "{state}"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn invalid_placement_flags_are_rejected_before_open() {
    let temp = workspace();
    let socket = temp.path().join("invalid.sock");
    let cases: &[&[&str]] = &[
        &["--partition-rows"],
        &["--partition-rows=0"],
        &["--partition-rows=257"],
        &["--hot-rows=0"],
        &["--partition-ms=1"],
        &["--partition-rows=1", "--hot-rows=1000001"],
        &["--partition-rows=1", "--partition-ms=0"],
        &["--partition-rows=1", "--partition-ms=60001"],
        &["--partition-rows=1", "--partition-rows=2"],
    ];
    for flags in cases {
        let mut args = vec!["serve", "missing", "--socket", socket.to_str().unwrap()];
        args.extend_from_slice(flags);
        let out = run_cli(&args);
        assert_eq!(out.status.code(), Some(2), "{flags:?}: {out:?}");
        assert!(!socket.exists());
    }
    let help = run_cli(&["help", "serve"]);
    assert_success(&help, "help serve");
    let text = String::from_utf8(help.stdout).unwrap();
    for s in [
        "--partition-rows",
        "--hot-rows",
        "--partition-ms",
        "older binaries",
    ] {
        assert!(text.contains(s));
    }
}

#[test]
fn initial_move_is_durable_after_kill_and_the_restored_store_can_finish_it() {
    let temp = workspace();
    let (root, info) = init_store(&temp);
    let socket = temp.path().join("start.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .group(8)
            .partition(3, 1, 60_000),
    );
    let mut client = Client::connect(&socket).unwrap();
    assert_eq!(
        server.ready["partition"],
        json!({"rows":3,"hot_rows":1,"interval_ms":60000})
    );
    let request = |i| {
        commit(
            &format!("write-{i}"),
            vec![put_at("doc", 10, &format!("sample {i}"))],
        )
    };
    for i in 1..=3 {
        assert_eq!(client.ok(request(i))["sequence"], i);
    }
    let first = client.ok(json!({"op":"partitions"}));
    assert_eq!(first["options"], server.ready["partition"]);
    assert_eq!(first["through"], 0);
    assert_eq!(first["pending"], false);
    for i in 4..=8 {
        assert_eq!(client.ok(request(i))["sequence"], i);
    }
    let moved = wait(&mut client, 3);
    assert_eq!(moved["pending"], true);
    assert_eq!(moved["hot_rows"], 5);
    assert_eq!(moved["batches"], 1);
    let before = client.ok(info_request());
    assert_eq!(before["store_id"], info["store_id"]);
    assert!(server.kill().code().is_none());
    drop(client);
    assert_eq!(recover(&root)["info"], before);
    let current = status(&root);
    for key in [
        "head",
        "store_id",
        "through",
        "packed_frame_bytes",
        "directory_bytes",
        "hot_rows",
        "partitions",
    ] {
        assert_eq!(current[key], moved[key], "{key}");
    }
    let package = temp.path().join("backup");
    let copy = temp.path().join("restored");
    for (op, src, dest) in [("backup", &root, &package), ("restore", &package, &copy)] {
        assert_success(
            &run_cli(&[op, src.to_str().unwrap(), dest.to_str().unwrap()]),
            op,
        );
    }
    assert_eq!(status(&copy), current);
    let end = temp.path().join("end.sock");
    let mut server = Server::start(
        &ServeSpec::new(&copy, &end)
            .partition(1, 0, 1)
            .maintenance("eager"),
    );
    let mut client = Client::connect(&end).unwrap();
    let final_state = wait(&mut client, 8);
    assert_eq!(final_state["pending"], false);
    assert_eq!(final_state["moved_transactions"], 5);
    assert_eq!(final_state["partitions"], 6);
    assert_eq!(
        final_state["packed_frame_bytes"],
        before["stored_frame_bytes"]
    );
    assert_eq!(client.ok(request(1))["sequence"], 1);
    assert_eq!(client.ok(info_request()), before);
    assert_eq!(client.ok(shutdown_request()), true);
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    let audit = run_cli(&["audit", copy.to_str().unwrap()]);
    assert_success(&audit, "audit");
    assert_eq!(stdout_json(&audit)["transactions"], 8);
    assert_eq!(status(&root), current);
}
