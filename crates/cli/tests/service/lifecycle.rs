use crate::harness::*;
use crate::wire::*;

use std::fs;
use std::time::Duration;

use serde_json::json;

#[test]
fn ops_001_supervisor_probe_and_shutdown_stay_on_one_connection() {
    let temp = workspace();
    let (root, initial) = init_store(&temp);
    let socket = temp.path().join("ops.sock");
    let spec = ServeSpec::new(&root, &socket)
        .group(8)
        .maintenance("auto")
        .max_clients(16)
        .idle_ms(60_000);
    let mut server = Server::start(&spec);
    let ready = &server.ready;
    assert_eq!(ready["ready"], true);
    assert_eq!(ready["v"], 1);
    assert_eq!(ready["store_id"], initial["store_id"]);
    assert_eq!(ready["socket"], json!(socket));
    assert_eq!(ready["max_clients"], 16);
    assert_eq!(ready["group_size"], 8);
    assert_eq!(ready["idle_ms"], 60_000);
    assert_eq!(ready["serial"], false);
    assert_eq!(ready["maintenance"]["mode"], "auto");
    for key in ["tier", "partition"] {
        assert_eq!(ready.get(key), Some(&serde_json::Value::Null));
    }

    let mut client = Client::connect(&socket).expect("connect");
    let info = client.ok(json!({"op":"info"}));
    assert_eq!(info, initial);
    let stats = client.ok(json!({"op":"commit_stats"}));
    assert_eq!(stats["group_size"], 8);
    assert_eq!(stats["positions"], 0);
    let maintenance = client.ok(json!({"op":"maintenance"}));
    assert_eq!(maintenance["store_id"], info["store_id"]);
    assert_eq!(maintenance["options"], ready["maintenance"]);
    for name in ["text_pending", "time_pending"] {
        assert!(maintenance[name].is_boolean(), "{name}");
    }
    // The production decoder is strict. Review any shape change with the owner.
    let expected = [
        "store_id",
        "options",
        "head",
        "text",
        "time",
        "text_pending",
        "time_pending",
        "selective_scans",
        "selective_scan_bytes",
        "text_batches",
        "time_batches",
        "text_transactions",
        "time_transactions",
        "decoded_bytes",
        "max_batch_transactions",
        "max_batch_bytes",
        "prepare_us",
        "writer_us",
        "max_writer_us",
    ];
    assert_eq!(maintenance.as_object().unwrap().len(), expected.len());
    for key in expected {
        assert!(maintenance.get(key).is_some(), "{key}");
    }
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    assert!(!socket.exists());
    assert_eq!(status_store(&root), initial);
}

#[test]
fn serve_reports_ready_serves_info_and_shuts_down_cleanly() {
    let temp = workspace();
    let (root, init_info) = init_store(&temp);
    let socket = temp.path().join("service.sock");
    let keep = temp.path().join("keep.txt");
    fs::write(&keep, b"keep").expect("write unrelated file");

    let mut server = Server::start(&ServeSpec::new(&root, &socket));
    assert_eq!(server.ready["ready"], json!(true));
    assert_eq!(server.ready["v"], json!(1));
    assert_eq!(server.ready["group_size"], 1);
    assert_eq!(server.ready["store_id"], init_info["store_id"]);

    let mut client = Client::connect(&socket).expect("connect");
    let info = client.ok(json!({"op": "info"}));
    assert_eq!(info, init_info, "info must equal the init StoreInfo");

    let cut = client.ok(json!({"op": "pin", "branch": "main", "at": null}));
    assert_eq!(cut["branch"], "main");
    assert_eq!(cut["sequence"], 0);
    assert_eq!(cut["store_id"], info["store_id"]);
    assert_eq!(cut["branch_id"], info["store_id"]);
    let pinned = client.ok(json!({"op": "pin", "branch": "main", "at": 0}));
    assert_eq!(pinned, cut);

    let outcome = client.ok(json!({"op": "outcome", "id": "never-submitted"}));
    assert!(outcome.is_null(), "an unknown request ID has no outcome");

    assert!(graceful_shutdown(&mut client));
    let closed = client.read_reply();
    assert!(
        closed.is_err(),
        "shutdown must close the connection, got {closed:?}"
    );

    let status = server.wait_exit(Duration::from_secs(10));
    assert!(status.success(), "graceful shutdown exits successfully");
    assert!(!socket.exists(), "graceful exit removes its own socket");
    assert!(keep.exists(), "unrelated paths are preserved");
    assert_eq!(fs::read(&keep).expect("read keep"), b"keep");

    let lines: Vec<_> = server
        .stdout_text()
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect();
    assert_eq!(lines.len(), 1, "serve writes exactly one stdout line");
    let ready: serde_json::Value = serde_json::from_str(&lines[0]).expect("ready line JSON");
    assert_eq!(ready["ready"], json!(true));

    assert_eq!(status_store(&root), init_info, "the store stays usable");
}

#[test]
fn grouped_admission_rejects_bad_widths_and_preserves_receipt_shape() {
    let temp = workspace();
    let (root, initial) = init_store(&temp);
    let socket = temp.path().join("publish.sock");
    for width in [0, 9] {
        let failed = Server::start_expect_exit(
            &ServeSpec::new(&root, &socket).group(width),
            Duration::from_secs(10),
        );
        assert_eq!(failed.status.code(), Some(2));
        assert!(!socket.exists());
    }
    let mut server = Server::start(&ServeSpec::new(&root, &socket).group(8));
    assert_eq!(server.ready["group_size"], 8);
    let mut client = Client::connect(&socket).unwrap();
    let req = commit("first", vec![put("a", "one"), put("b", "two")]);
    let receipt = client.ok(req.clone());
    assert_eq!(
        receipt,
        json!({"store_id":initial["store_id"],"sequence":1,"events":2})
    );
    assert_eq!(client.ok(req), receipt);
    assert_eq!(
        client.ok(json!({"op":"commit_stats"})),
        json!({
            "group_size":8,"requests":2,"positions":1,"durable_commits":1,"shared_commits":0,"shared_positions":0,
            "replays":1,"rejected":0,"failed":0,"largest_group":1,"isolated_batches":0
        })
    );
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

#[test]
fn command_client_and_stop_manage_an_existing_service() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("cli.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket));
    let input = temp.path().join("command.json");
    std::fs::write(&input,br#"{"op":"commit","request":{"request_id":"direct","mutations":[{"entity":"one","operation":{"kind":"put","payload":"value"}}]}}"#).unwrap();
    let path = socket.to_str().unwrap();
    let response = run_cli(&[
        "request",
        input.to_str().unwrap(),
        "--socket",
        path,
        "--pretty",
    ]);
    assert_success(&response, "request");
    assert_eq!(stdout_json(&response)["sequence"], 1);
    std::fs::write(&input, br#"{"op":"begin","id":"no-session"}"#).unwrap();
    assert_eq!(
        run_cli(&["request", input.to_str().unwrap(), "--socket", path])
            .status
            .code(),
        Some(2)
    );
    let stop = run_cli(&["stop", "--socket", path]);
    assert_success(&stop, "stop");
    assert_eq!(stdout_json(&stop)["shutdown_requested"], true);
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    assert_eq!(status_store(&root)["head"], 1);
}
