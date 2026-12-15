use crate::harness::*;
use crate::wire::*;

use std::time::Duration;

use serde_json::json;

#[test]
fn kill_after_one_grouped_ack_resolves_the_unobserved_tail_by_id() {
    let temp = workspace();
    let (root, initial) = init_store(&temp);
    let socket = temp.path().join("wave.sock");
    let mut process = Server::start(&ServeSpec::new(&root, &socket).group(8));
    let mut sockets: Vec<_> = (0..8).map(|_| Client::connect(&socket).unwrap()).collect();
    let requests: Vec<_> = (0..8)
        .map(|i| {
            commit(
                &format!("edit/{i}"),
                vec![
                    put_at("hot", 5, &format!("color{i}")),
                    put(&format!("event/{i}"), "accepted"),
                ],
            )
        })
        .collect();
    for (peer, request) in sockets.iter_mut().zip(&requests) {
        peer.send_request(request).unwrap();
    }
    let seen = sockets[0].read_reply().unwrap().into_result();
    assert!(!process.kill().success());
    drop(sockets);
    let recovered = recover(&root);
    let head = recovered["info"]["head"].as_u64().unwrap();
    assert!((seen["sequence"].as_u64().unwrap()..=8).contains(&head));
    assert_eq!(recovered["info"]["events"], head * 2);
    let new_socket = temp.path().join("resume.sock");
    let mut process = Server::start(&ServeSpec::new(&root, &new_socket).group(8));
    let mut peer = Client::connect(&new_socket).unwrap();
    let mut assigned = std::collections::BTreeMap::new();
    for (i, request) in requests.into_iter().enumerate().rev() {
        let prior = peer.ok(json!({"op":"outcome","id":format!("edit/{i}")}));
        let receipt = peer.ok(request);
        let n = receipt["sequence"].as_u64().unwrap();
        assert_eq!(receipt["store_id"], initial["store_id"]);
        assert_eq!(receipt["events"], 2);
        if i == 0 {
            assert_eq!(seen, receipt);
        }
        if n <= head {
            assert_eq!(prior["sequence"], n);
        } else {
            assert!(prior.is_null());
        }
        assert!(assigned.insert(n, i).is_none());
    }
    assert_eq!(
        assigned.keys().copied().collect::<Vec<_>>(),
        (1..=8).collect::<Vec<_>>()
    );
    let stats = peer.ok(json!({"op":"commit_stats"}));
    assert_eq!(stats["replays"], head);
    assert_eq!(stats["positions"], 8 - head);
    let cut = peer.ok(json!({"op":"pin","branch":"main"}));
    assert_eq!(cut["sequence"], 8);
    let page = peer.ok(json!({"op":"feed","cut":cut,"after":0}));
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 8);
    for (k, tx) in items.iter().enumerate() {
        let i = assigned[&(k as u64 + 1)];
        assert_eq!(tx["request_id"], format!("edit/{i}"));
        assert_eq!(tx["events"][0]["operation"]["payload"], format!("color{i}"));
        assert_eq!(tx["events"][1]["entity"], format!("event/{i}"));
    }
    assert!(graceful_shutdown(&mut peer));
    assert!(process.wait_exit(Duration::from_secs(10)).success());
}

#[test]
fn killed_server_recovers_with_receipts_and_pending_subscriptions() {
    let temp = workspace();
    let (root, init_info) = init_store(&temp);
    let socket = temp.path().join("first.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket));

    let mut client = Client::connect(&socket).expect("connect");
    let status = subscribe_ok(&mut client, "orders", 0);
    assert_eq!(status["started_after"], 0);
    assert_eq!(status["head"], 0);

    let request = commit_request("tx-kill", vec![put("a", "one"), put_at("b", 9, "two")]);
    let receipt = client.ok(json!({"op": "commit", "request": request.clone()}));
    assert_eq!(receipt["store_id"], init_info["store_id"]);
    assert_eq!(receipt["sequence"], 1);
    assert_eq!(receipt["events"], 2);

    let delivery = poll_ok(&mut client, "orders");
    assert_eq!(delivery["after"], 0);
    assert_eq!(delivery["through"], 1);
    let token = delivery["token"]
        .as_str()
        .expect("pending token")
        .to_string();
    let items = delivery["items"].clone();
    assert_eq!(items.as_array().expect("items").len(), 1);
    drop(client);

    let status = server.kill();
    assert!(!status.success(), "SIGKILL does not look like a clean exit");

    let recovered = recover(&root);
    assert_eq!(recovered["info"]["store_id"], init_info["store_id"]);
    assert_eq!(recovered["info"]["head"], 1);
    assert_eq!(recovered["info"]["events"], 2);

    let fresh = temp.path().join("second.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &fresh));
    let mut client = Client::connect(&fresh).expect("connect");

    let replayed = client.ok(json!({"op": "commit", "request": request}));
    assert_eq!(replayed, receipt, "recovery retains the durable receipt");

    let again = poll_ok(&mut client, "orders");
    assert_eq!(
        again["token"], token,
        "the pending delivery keeps its token"
    );
    assert_eq!(again["items"], items, "the pending delivery is replayed");
    assert_eq!(again["through"], 1);
    assert_eq!(again["after"], 0);

    let acked = client.ok(json!({"op": "ack", "name": "orders", "token": token}));
    assert_eq!(acked["acknowledged"], 1);
    assert!(acked["pending_through"].is_null());

    let drained = poll_ok(&mut client, "orders");
    assert!(drained["items"].as_array().expect("items").is_empty());
    assert!(drained["token"].is_null());
    assert_eq!(drained["after"], 1);

    let idempotent = subscribe_ok(&mut client, "orders", 0);
    assert_eq!(idempotent["acknowledged"], 1);
    assert_eq!(idempotent["lag"], 0);

    let other = subscribe_ok(&mut client, "other", 1);
    assert_eq!(other["started_after"], 1);

    let (code, message) = client.error(json!({"op": "subscribe", "name": "orders", "after": 1}));
    assert!(!code.is_empty());
    assert!(!message.is_empty());
    let (code, message) = client.error(json!({"op": "poll", "name": "missing", "wait_ms": 0}));
    assert!(!code.is_empty());
    assert!(!message.is_empty());

    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}
