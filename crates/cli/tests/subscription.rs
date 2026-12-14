mod common;

use common::*;
use serde_json::Value;

fn ingest_two(root: &str, temp: &tempfile::TempDir) -> Value {
    let input = temp.path().join("input.ndjson");
    write_input(&input, TWO_TRANSACTIONS);
    let output = run(&["ingest", root, path_str(&input)]);
    assert_ok(&output);
    stdout_json(&output)
}

fn subscribe(root: &str, name: &str, after: &str) -> Value {
    stdout_json(&run(&["subscribe", root, name, "--after", after]))
}

fn poll(root: &str, name: &str) -> Value {
    stdout_json(&run(&["poll", root, name]))
}

#[test]
fn subscription_survives_reopen_and_redelivers_until_ack() {
    let (temp, root) = initialized_store();
    let status = stdout_json(&run(&["subscribe", &root, "orders"]));
    assert_eq!(status["name"], "orders");
    assert_eq!(status["started_after"], 0);
    assert_eq!(status["acknowledged"], 0);
    assert_eq!(status["head"], 0);
    assert_eq!(status["lag"], 0);
    assert!(status["pending_through"].is_null());

    let empty = poll(&root, "orders");
    assert_eq!(empty["name"], "orders");
    assert_eq!(empty["after"], 0);
    assert_eq!(empty["through"], 0);
    assert!(empty["items"].as_array().unwrap().is_empty());
    assert!(empty["token"].is_null());

    ingest_two(&root, &temp);

    let info = stdout_json(&run(&["status", &root]));
    assert_eq!(info["head"], 2);
    let reopened = poll(&root, "orders");
    assert_eq!(reopened["items"].as_array().unwrap().len(), 2);
    assert_eq!(reopened["cut"]["sequence"], 2);
    assert_eq!(reopened["through"], 2);
    let token = reopened["token"]
        .as_str()
        .expect("pending token")
        .to_string();

    let replay = poll(&root, "orders");
    assert_eq!(replay["items"], reopened["items"]);
    assert_eq!(replay["token"], token.as_str());

    let acked = stdout_json(&run(&["ack", &root, "orders", &token]));
    assert_eq!(acked["acknowledged"], 2);
    assert!(acked["pending_through"].is_null());
    let reacked = stdout_json(&run(&["ack", &root, "orders", &token]));
    assert_eq!(reacked["acknowledged"], 2);

    let drained = poll(&root, "orders");
    assert!(drained["items"].as_array().unwrap().is_empty());
    assert_eq!(drained["after"], 2);
    assert!(drained["token"].is_null());
}

#[test]
fn two_consumers_track_independent_positions() {
    let (temp, root) = initialized_store();
    ingest_two(&root, &temp);
    let first = subscribe(&root, "first", "0");
    assert_eq!(first["lag"], 2);
    let second = subscribe(&root, "second", "1");
    assert_eq!(second["started_after"], 1);
    assert_eq!(second["lag"], 1);

    let first_page = poll(&root, "first");
    assert_eq!(first_page["items"].as_array().unwrap().len(), 2);
    let second_page = poll(&root, "second");
    assert_eq!(second_page["items"].as_array().unwrap().len(), 1);
    assert_eq!(second_page["items"][0]["sequence"], 2);

    let first_token = first_page["token"]
        .as_str()
        .expect("first token")
        .to_string();
    assert_ok(&run(&["ack", &root, "first", &first_token]));
    let first_status = stdout_json(&run(&["subscription", &root, "first"]));
    assert_eq!(first_status["acknowledged"], 2);
    assert_eq!(first_status["lag"], 0);
    let second_status = stdout_json(&run(&["subscription", &root, "second"]));
    assert_eq!(second_status["acknowledged"], 1);
}

#[test]
fn foreign_and_unknown_tokens_are_rejected() {
    let (temp, root) = initialized_store();
    ingest_two(&root, &temp);
    subscribe(&root, "a", "0");
    subscribe(&root, "b", "1");
    let a_token = poll(&root, "a")["token"].as_str().unwrap().to_string();
    let b_token = poll(&root, "b")["token"].as_str().unwrap().to_string();
    assert_eq!(
        run(&["ack", &root, "a", &b_token]).status.code(),
        Some(1),
        "a token from another subscription must be rejected"
    );
    assert_eq!(
        run(&["ack", &root, "a", "not-a-token"]).status.code(),
        Some(1)
    );
    let status = stdout_json(&run(&["subscription", &root, "a"]));
    assert_eq!(status["acknowledged"], 0, "a refused ack must not advance");
    assert_ok(&run(&["ack", &root, "b", &b_token]));
    assert_eq!(run(&["ack", &root, "a", &a_token]).status.code(), Some(0));
}

#[test]
fn unknown_names_fail_without_masking_data() {
    let (_temp, root) = initialized_store();
    let root = root.as_str();
    for command in [
        vec!["subscription", root, "missing"],
        vec!["poll", root, "missing"],
        vec!["ack", root, "missing", "token"],
    ] {
        let output = run(&command);
        assert_eq!(output.status.code(), Some(1), "{command:?}");
        assert!(output.stdout.is_empty(), "a failure must not emit a page");
    }
}

#[test]
fn budget_and_argument_validation() {
    let (_temp, root) = initialized_store();
    assert_eq!(
        run(&["subscribe", &root, "n", "--after", "x"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        run(&["subscribe", &root, "n", "--bogus"]).status.code(),
        Some(2)
    );
    assert_eq!(
        run(&["poll", &root, "n", "--rows", "0"]).status.code(),
        Some(2)
    );
    assert_eq!(
        run(&["poll", &root, "n", "--wait-ms", "60001"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(run(&["poll", &root]).status.code(), Some(2));
    assert_eq!(run(&["ack", &root, "n"]).status.code(), Some(2));
    assert_eq!(run(&["subscribe", &root]).status.code(), Some(2));

    subscribe(&root, "n", "0");
    let pretty = stdout_json(&run(&[
        "subscription",
        &root,
        "n",
        "--pretty",
        "--cache-bytes",
        "1048576",
    ]));
    assert_eq!(pretty["name"], "n");
    let pretty_poll = stdout_json(&run(&["poll", &root, "n", "--pretty"]));
    assert_eq!(pretty_poll["name"], "n");
    assert_eq!(
        run(&["subscribe", &root, "n", "--after", "0"])
            .status
            .code(),
        Some(0),
        "the same original start is idempotent"
    );
    assert_eq!(
        run(&["subscribe", &root, "n", "--after", "1"])
            .status
            .code(),
        Some(1),
        "a different start must not reset a subscription"
    );
}

#[test]
fn smaller_budgets_refuse_a_pending_page_instead_of_splitting_it() {
    let (temp, root) = initialized_store();
    ingest_two(&root, &temp);
    subscribe(&root, "budget", "0");
    let page = poll(&root, "budget");
    assert_eq!(page["items"].as_array().unwrap().len(), 2);
    let refused = run(&["poll", &root, "budget", "--rows", "1"]);
    assert_eq!(refused.status.code(), Some(1));
    let status = stdout_json(&run(&["subscription", &root, "budget"]));
    assert_eq!(status["acknowledged"], 0);
    let replay = poll(&root, "budget");
    assert_eq!(replay["items"], page["items"]);
    assert_eq!(replay["token"], page["token"]);
}

#[test]
fn busy_at_wait_deadline_is_not_an_empty_delivery() {
    let (_temp, root) = initialized_store();
    let mut db = qoredb::Store::open(&root, qoredb::StoreOptions::default()).unwrap();
    db.subscribe("busy", 0).unwrap();
    let result = run(&["poll", &root, "busy", "--wait-ms", "10"]);
    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("busy"));
}

#[test]
fn a_blocked_output_pipe_does_not_hold_the_writer_lock() {
    use qoredb::{CommitRequest, Mutation, Operation, Store, StoreOptions};
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    let (_temp, root) = initialized_store();
    let opts = StoreOptions::default();
    let mut db = Store::open(&root, opts).unwrap();
    db.subscribe("pipe", 0).unwrap();
    let mut child = qoredb()
        .args(["poll", &root, "pipe", "--wait-ms=10000"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut write = CommitRequest {
        request_id: "first".into(),
        mutations: vec![Mutation {
            entity: "a".into(),
            event_time: None,
            operation: Operation::Put {
                payload: "large".repeat(100_000),
            },
        }],
    };
    db.commit(&write).unwrap();
    drop(db);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(mut db) = Store::try_open_without_full_repair(&root, opts).unwrap()
            && db
                .subscriber("pipe")
                .unwrap()
                .status()
                .unwrap()
                .pending_through
                == Some(1)
        {
            write.request_id = "second".into();
            db.commit(&write).unwrap();
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("subscriber did not yield the store before writing to stdout");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let out = child.wait_with_output().unwrap();
    assert_ok(&out);
    let delivered = stdout_json(&out);
    assert_eq!(delivered["through"], 1);
    assert_eq!(poll(&root, "pipe"), delivered);
    let current = stdout_json(&run(&["subscription", &root, "pipe"]));
    assert_eq!(current["lag"], 2);
}
