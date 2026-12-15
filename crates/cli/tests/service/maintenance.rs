//! Operator tests for the serve maintenance flags and for automatic catch-up
//! of a partial text index across process loss and a fresh socket.

use crate::harness::*;
use crate::wire::*;

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const CORPUS: &str = concat!(
    "{\"request_id\":\"tx-1\",\"mutations\":[{\"entity\":\"a\",\"operation\":{\"kind\":\"put\",\"payload\":\"alpha one\"}}]}\n",
    "{\"request_id\":\"tx-2\",\"mutations\":[{\"entity\":\"b\",\"operation\":{\"kind\":\"put\",\"payload\":\"alpha two\"}}]}\n",
    "{\"request_id\":\"tx-3\",\"mutations\":[{\"entity\":\"c\",\"operation\":{\"kind\":\"put\",\"payload\":\"alpha three\"}}]}\n",
    "{\"request_id\":\"tx-4\",\"mutations\":[{\"entity\":\"d\",\"operation\":{\"kind\":\"put\",\"payload\":\"alpha four\"}}]}\n",
    "{\"request_id\":\"tx-5\",\"mutations\":[{\"entity\":\"e\",\"operation\":{\"kind\":\"put\",\"payload\":\"alpha five\"}}]}\n",
    "{\"request_id\":\"tx-6\",\"mutations\":[{\"entity\":\"f\",\"operation\":{\"kind\":\"put\",\"payload\":\"needlemarker six\"}}]}\n",
);

const COUNTERS: &[&str] = &[
    "selective_scans",
    "text_batches",
    "time_batches",
    "text_transactions",
    "time_transactions",
    "decoded_bytes",
    "max_batch_transactions",
    "max_batch_bytes",
];

fn stop_server(server: &mut Server, socket: &Path) {
    let stop = run_cli(&["stop", "--socket", socket.to_str().expect("utf-8 socket")]);
    assert_success(&stop, "stop");
    assert!(
        server.wait_exit(Duration::from_secs(30)).success(),
        "graceful shutdown must succeed"
    );
}

fn maintenance_status(client: &mut Client) -> Value {
    client.ok(json!({"op": "maintenance"}))
}

fn wait_for_status(
    client: &mut Client,
    label: &str,
    timeout: Duration,
    ready: impl Fn(&Value) -> bool,
) -> Value {
    let deadline = Instant::now() + timeout;
    loop {
        let status = maintenance_status(client);
        if ready(&status) {
            return status;
        }
        if Instant::now() >= deadline {
            panic!("{label} did not happen within {timeout:?}; last status: {status}");
        }
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn serve_rejects_invalid_and_conflicting_maintenance_flags() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let root = root.to_str().expect("utf-8 root").to_owned();
    let socket = temp.path().join("usage.sock");
    let socket_text = socket.to_str().expect("utf-8 socket").to_owned();

    let cases: &[&[&str]] = &[
        &["--maintenance"],
        &["--maintenance", "sometimes"],
        &["--maintenance", "OFF"],
        &["--maintenance-rows", "4"],
        &["--maintenance", "off", "--maintenance-rows", "4"],
        &["--maintenance", "off", "--maintenance-ms", "10"],
        &["--maintenance", "auto", "--maintenance-rows", "0"],
        &["--maintenance", "auto", "--maintenance-rows", "17"],
        &["--maintenance", "auto", "--maintenance-rows", "many"],
        &["--maintenance", "auto", "--maintenance-ms", "0"],
        &["--maintenance", "eager", "--maintenance-ms", "60001"],
    ];
    for case in cases {
        let mut argv: Vec<&str> = vec!["serve", &root, "--socket", &socket_text];
        argv.extend_from_slice(case);
        let output = run_cli(&argv);
        assert_eq!(
            output.status.code(),
            Some(2),
            "argv {case:?} must be a usage error; stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !output.stderr.is_empty(),
            "argv {case:?} must explain the refusal"
        );
        assert!(!socket.exists(), "argv {case:?} must not bind a socket");
    }

    let help = run_cli(&["help", "serve"]);
    assert_success(&help, "help serve");
    let text = String::from_utf8_lossy(&help.stdout).into_owned();
    for flag in [
        "--maintenance off|auto|eager",
        "--maintenance-rows",
        "--maintenance-ms",
    ] {
        assert!(
            text.contains(flag),
            "help serve must document {flag}: {text}"
        );
    }
}

#[test]
fn readiness_and_status_report_exact_maintenance_settings() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let root_text = root.to_str().expect("utf-8 root").to_owned();
    let corpus = temp.path().join("corpus.ndjson");
    fs::write(&corpus, CORPUS).expect("write corpus");
    let ingested = run_cli(&["ingest", &root_text, corpus.to_str().expect("utf-8 corpus")]);
    assert_success(&ingested, "ingest");

    let default_socket = temp.path().join("default.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &default_socket));
    assert_eq!(
        server.ready["maintenance"],
        json!({"mode":"off","rows":8,"interval_ms":25}),
        "maintenance defaults to off with rows 8 and 25 ms"
    );
    assert_eq!(server.ready["group_size"], 1);
    assert_eq!(server.ready["serial"], false);

    let input = temp.path().join("maintenance.json");
    fs::write(&input, br#"{"op":"maintenance"}"#).expect("write maintenance request");
    let response = run_cli(&[
        "request",
        input.to_str().expect("utf-8 input"),
        "--socket",
        default_socket.to_str().expect("utf-8 socket"),
    ]);
    assert_success(&response, "request maintenance");
    let status = stdout_json(&response);
    assert_eq!(
        status["options"],
        json!({"mode":"off","rows":8,"interval_ms":25}),
        "status echoes the configured options: {status}"
    );
    assert_eq!(status["head"], 6);
    assert!(
        status["text"].is_null(),
        "a store without a text index reports null: {status}"
    );
    assert_eq!(status["time"]["complete"], true);
    assert_eq!(status["time"]["through"], 6);
    assert_eq!(status["text_pending"], false);
    assert_eq!(status["time_pending"], false);
    for counter in COUNTERS {
        assert_eq!(status[*counter], 0, "{counter} starts at zero: {status}");
    }
    stop_server(&mut server, &default_socket);

    let auto_socket = temp.path().join("auto.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &auto_socket).maintenance("auto"));
    assert_eq!(
        server.ready["maintenance"],
        json!({"mode":"auto","rows":8,"interval_ms":25})
    );
    stop_server(&mut server, &auto_socket);
    let absent = run_cli(&["index", root.to_str().expect("utf-8 root"), "--status"]);
    assert_success(&absent, "index --status after auto");
    assert!(
        stdout_json(&absent).is_null(),
        "auto leaves a six-transaction store unindexed: no scan cut reaches 8"
    );

    let eager_socket = temp.path().join("eager.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &eager_socket)
            .maintenance("eager")
            .maintenance_rows(3)
            .maintenance_ms(60_000)
            .serial()
            .group(4),
    );
    assert_eq!(
        server.ready["maintenance"],
        json!({"mode":"eager","rows":3,"interval_ms":60000}),
        "readiness carries the exact requested settings"
    );
    assert_eq!(server.ready["serial"], true, "--serial stays independent");
    assert_eq!(
        server.ready["group_size"], 4,
        "--group-size stays independent"
    );
    stop_server(&mut server, &eager_socket);
    assert_eq!(status_store(&root)["head"], 6, "maintenance adds no writes");
}

#[test]
fn automatic_maintenance_resumes_partial_text_index_across_process_loss() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let root = root.to_str().expect("utf-8 root").to_owned();
    let corpus = temp.path().join("corpus.ndjson");
    fs::write(&corpus, CORPUS).expect("write corpus");
    let ingested = run_cli(&["ingest", &root, corpus.to_str().expect("utf-8 corpus")]);
    assert_success(&ingested, "ingest");

    let partial = run_cli(&["index", &root, "--limit", "2"]);
    assert_success(&partial, "index --limit 2");
    let progress = stdout_json(&partial);
    assert_eq!(progress["head"], 6);
    assert_eq!(progress["through"], 2);
    assert_eq!(progress["complete"], false);

    let socket = temp.path().join("partial.sock");
    let mut server = Server::start(
        &ServeSpec::new(Path::new(&root), &socket)
            .maintenance("auto")
            .maintenance_rows(1)
            .maintenance_ms(60_000),
    );
    let mut client = Client::connect(&socket).expect("connect partial server");
    let status = wait_for_status(
        &mut client,
        "the first maintenance batch",
        Duration::from_secs(90),
        |status| status["text"]["through"].as_u64() == Some(3),
    );
    assert_eq!(
        status["options"],
        json!({"mode":"auto","rows":1,"interval_ms":60000})
    );
    assert_eq!(status["head"], 6);
    assert_eq!(status["text"]["complete"], false);
    assert_eq!(status["text_pending"], true);
    assert_eq!(
        status["text_batches"], 1,
        "the 60 s delay follows the first batch: {status}"
    );
    assert_eq!(
        status["text_transactions"], 1,
        "rows=1 bounds one batch to one transaction: {status}"
    );
    assert_eq!(status["max_batch_transactions"], 1);
    assert!(
        status["decoded_bytes"]
            .as_u64()
            .is_some_and(|bytes| bytes > 0),
        "the batch decoded transaction frames: {status}"
    );

    let killed = server.kill();
    assert!(
        killed.code().is_none(),
        "serve was killed by a signal, not exited: {killed}"
    );
    drop(client);

    let recovered = recover(Path::new(&root));
    assert_eq!(
        recovered["info"]["head"], 6,
        "the store keeps its committed head: {recovered}"
    );
    assert_eq!(recovered["info"]["events"], 6);

    let observed = run_cli(&["index", &root, "--status"]);
    assert_success(&observed, "index --status after process loss");
    let progress = stdout_json(&observed);
    assert_eq!(progress["through"], 3, "the first batch is durable");
    assert_eq!(progress["head"], 6);
    assert_eq!(progress["complete"], false);

    let resumed = temp.path().join("resumed.sock");
    let mut server = Server::start(
        &ServeSpec::new(Path::new(&root), &resumed)
            .maintenance("auto")
            .maintenance_rows(8)
            .maintenance_ms(5),
    );
    let mut client = Client::connect(&resumed).expect("connect resumed server");
    let status = wait_for_status(
        &mut client,
        "text index catch-up on the fresh socket",
        Duration::from_secs(90),
        |status| status["text"]["complete"].as_bool() == Some(true),
    );
    assert_eq!(
        status["text"]["through"], 6,
        "the resumed index reaches the head: {status}"
    );
    assert_eq!(status["head"], 6);
    assert_eq!(status["text_pending"], false);
    assert_eq!(
        status["text_transactions"], 3,
        "status counts restart with the process: {status}"
    );
    assert_eq!(
        status["text_batches"], 1,
        "the three remaining transactions fit one batch: {status}"
    );

    let input = temp.path().join("resumed-maintenance.json");
    fs::write(&input, br#"{"op":"maintenance"}"#).expect("write maintenance request");
    let response = run_cli(&[
        "request",
        input.to_str().expect("utf-8 input"),
        "--socket",
        resumed.to_str().expect("utf-8 socket"),
    ]);
    assert_success(&response, "request maintenance");
    assert_eq!(stdout_json(&response)["text"]["complete"], true);

    stop_server(&mut server, &resumed);

    let final_status = run_cli(&["index", &root, "--status"]);
    assert_success(&final_status, "index --status after catch-up");
    let progress = stdout_json(&final_status);
    assert_eq!(progress["through"], 6);
    assert_eq!(progress["complete"], true);

    let found = run_cli(&["search", &root, "needlemarker"]);
    assert_success(&found, "search after automatic catch-up");
    let page = stdout_json(&found);
    assert_eq!(
        page["path"], "index",
        "the completed index answers the search: {page}"
    );
    assert_eq!(
        page["total_hits"], 1,
        "the transaction indexed after the restart is found: {page}"
    );
}
