use crate::harness::*;
use crate::wire::*;

use std::thread;
use std::time::Duration;

use serde_json::json;

#[test]
fn partial_input_and_a_nonreading_client_do_not_block_another_commit() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("service.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket).idle_ms(60_000));

    let mut watcher = Client::connect(&socket).expect("connect");
    subscribe_ok(&mut watcher, "watch", 0);

    let mut partial = Client::connect(&socket).expect("connect");
    let body = serde_json::to_vec(&json!({
        "v": 1,
        "request": {
            "op": "commit",
            "request": commit_request("tx-partial", vec![put("p", "partial")]),
        },
    }))
    .expect("encode partial commit");
    let split = body.len() / 2;
    partial
        .write_declared_len(u32::try_from(body.len()).expect("frame length"))
        .expect("write partial header");
    partial
        .write_bytes(&body[..split])
        .expect("write partial body");

    let mut nonreader = Client::connect(&socket).expect("connect");
    let large = "s".repeat(1024 * 1024);
    let committed = nonreader.ok(commit("tx-nonreader", vec![put("n", &large)]));
    let pin = watcher.ok(json!({"op":"pin","branch":"main","at":committed["sequence"]}));
    nonreader
        .send_request(&json!({"op":"point","cut":pin,"entity":"n","selector":"latest"}))
        .unwrap();
    let size = nonreader.read_prefix().unwrap();
    assert!(size > 1024 * 1024);

    let mut worker = Client::connect_with(&socket, Duration::from_secs(5), Duration::from_secs(5))
        .expect("connect");
    let receipt = worker.ok(commit("tx-worker", vec![put("w", "one")]));
    assert_eq!(receipt["events"], 1);

    let info = wait_for_head(&mut watcher, 2);
    assert_eq!(info["events"], 2, "the partial frame must not commit");

    let delivery = poll_ok(&mut watcher, "watch");
    let mut ids: Vec<String> = delivery["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|transaction| {
            transaction["request_id"]
                .as_str()
                .expect("request_id")
                .to_string()
        })
        .collect();
    ids.sort();
    assert_eq!(ids, vec!["tx-nonreader", "tx-worker"]);

    drop(partial);
    drop(nonreader);
    drop(watcher);
    assert!(graceful_shutdown(&mut worker));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

#[test]
fn max_clients_refuses_overload_and_reuses_a_released_slot() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("service.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket).max_clients(2));

    let mut setup = Client::connect(&socket).expect("connect");
    subscribe_ok(&mut setup, "first", 0);
    subscribe_ok(&mut setup, "second", 0);
    drop(setup);

    let mut active = connect_ready(&socket, Duration::from_secs(10));
    active
        .send_request(&poll_request("first", 5_000))
        .expect("start a blocking poll");
    let mut idle = connect_ready(&socket, Duration::from_secs(10));
    assert_eq!(idle.ok(info_request())["head"], 0);

    assert_overload_refused(&socket);

    drop(idle);
    let mut accepted = connect_ready(&socket, Duration::from_secs(10));
    assert_eq!(accepted.ok(info_request())["head"], 0);

    drop(active);
    assert!(graceful_shutdown(&mut accepted));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

#[test]
fn disconnected_long_poll_releases_the_last_slot() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("service.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket).max_clients(1));
    let mut blocked = Client::connect(&socket).unwrap();
    subscribe_ok(&mut blocked, "waiting", 0);
    blocked
        .send_request(&poll_request("waiting", 60_000))
        .unwrap();
    drop(blocked);
    let mut other = connect_ready(&socket, Duration::from_secs(5));
    assert!(graceful_shutdown(&mut other));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

#[test]
fn idle_deadline_closes_the_connection_but_not_the_server() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("service.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket).idle_ms(300));

    let mut client = Client::connect_with(&socket, Duration::from_secs(5), Duration::from_secs(5))
        .expect("connect");
    assert_eq!(client.ok(info_request())["head"], 0);

    match client.read_reply() {
        Ok(Reply::Error { code, message }) => {
            assert!(!code.is_empty());
            assert!(!message.is_empty());
        }
        Ok(Reply::Result(value)) => panic!("an idle deadline produced a result: {value}"),
        Err(error) => assert!(
            is_closed(&error),
            "idle deadline must close the connection, got {error}"
        ),
    }

    assert!(server.is_running(), "an idle deadline must not stop serve");
    let mut fresh = connect_ready(&socket, Duration::from_secs(10));
    assert_eq!(fresh.ok(info_request())["head"], 0);
    assert!(graceful_shutdown(&mut fresh));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

#[test]
fn concurrent_clients_commit_distinct_transactions_and_shut_down() {
    let temp = workspace();
    let (root, init_info) = init_store(&temp);
    let socket = temp.path().join("service.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket));

    let mut handles = Vec::new();
    for index in 0..4 {
        let socket = socket.clone();
        handles.push(thread::spawn(move || {
            let mut client = Client::connect(&socket).expect("connect");
            client.ok(commit(
                &format!("tx-{index}"),
                vec![put(&format!("entity-{index}"), "value")],
            ))
        }));
    }
    let mut receipts = Vec::new();
    for handle in handles {
        receipts.push(handle.join().expect("client thread"));
    }

    let mut sequences: Vec<u64> = receipts
        .iter()
        .map(|receipt| receipt["sequence"].as_u64().expect("sequence"))
        .collect();
    sequences.sort_unstable();
    assert_eq!(
        sequences,
        vec![1, 2, 3, 4],
        "commits get distinct positions"
    );
    for receipt in &receipts {
        assert_eq!(receipt["events"], 1);
        assert_eq!(receipt["store_id"], init_info["store_id"]);
    }

    let mut inspector = connect_ready(&socket, Duration::from_secs(10));
    let info = wait_for_head(&mut inspector, 4);
    assert_eq!(info["events"], 4);

    assert!(graceful_shutdown(&mut inspector));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    assert!(!socket.exists(), "graceful exit removes its own socket");
}

#[test]
fn graceful_shutdown_closes_other_connected_clients() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("service.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket));

    let mut caller = Client::connect(&socket).expect("connect caller");
    let mut bystander =
        Client::connect_with(&socket, Duration::from_secs(5), Duration::from_secs(5))
            .expect("connect bystander");
    caller.ok(info_request());
    bystander.ok(info_request());

    assert!(graceful_shutdown(&mut caller));
    let closed = bystander.read_reply();
    assert!(
        closed.as_ref().err().is_some_and(is_closed),
        "shutdown must close other clients, got {closed:?}"
    );

    assert!(server.wait_exit(Duration::from_secs(10)).success());
    assert!(!socket.exists());
}

#[test]
fn serial_serve_accepts_sequential_commits() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("service.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket).serial());

    let mut client = Client::connect(&socket).expect("connect");
    let first = client.ok(commit("tx-first", vec![put("a", "one")]));
    let second = client.ok(commit("tx-second", vec![put("b", "two")]));
    assert_eq!(first["sequence"], 1);
    assert_eq!(second["sequence"], 2);
    let info = client.ok(info_request());
    assert_eq!(info["head"], 2);
    assert_eq!(info["events"], 2);

    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}
