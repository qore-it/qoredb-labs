use crate::harness::*;
use crate::wire::*;

use std::time::Duration;

use serde_json::json;

#[test]
fn a_commit_whose_reply_is_lost_is_durable_and_retryable() {
    for width in [1, 8] {
        lost_reply(width);
    }
}

fn lost_reply(width: u32) {
    let temp = workspace();
    let (root, init_info) = init_store(&temp);
    let socket = temp.path().join("service.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket).group(width));

    let mut setup = Client::connect(&socket).expect("connect");
    let status = subscribe_ok(&mut setup, "live", 0);
    assert_eq!(status["started_after"], 0);
    drop(setup);

    let request = commit_request(
        "tx-lost",
        vec![put("alpha", "one"), put_at("beta", 7, "two")],
    );
    let mut lost = Client::connect(&socket).expect("connect");
    lost.send_request(&json!({"op": "commit", "request": request.clone()}))
        .expect("send the full commit frame");
    drop(lost);

    let mut observer = Client::connect(&socket).expect("connect");
    let info = wait_for_head(&mut observer, 1);
    assert_eq!(info["events"], 2);

    let delivery = poll_ok(&mut observer, "live");
    assert_eq!(delivery["after"], 0);
    assert_eq!(delivery["through"], 1);
    let items = delivery["items"].as_array().expect("delivery items");
    assert_eq!(items.len(), 1);
    let transaction = &items[0];
    assert_eq!(transaction["request_id"], "tx-lost");
    let events = transaction["events"]
        .as_array()
        .expect("transaction events");
    assert_eq!(events.len(), 2);
    assert_eq!(events[0]["entity"], "alpha");
    assert_eq!(events[1]["event_time"], 7);
    let token = delivery["token"]
        .as_str()
        .expect("pending token")
        .to_string();
    assert_eq!(token.len(), 64, "delivery tokens are 32 byte hex");

    let receipt = observer.ok(json!({"op": "commit", "request": request.clone()}));
    assert_eq!(receipt["store_id"], init_info["store_id"]);
    assert_eq!(receipt["sequence"], transaction["sequence"]);
    assert_eq!(receipt["store_id"], transaction["store_id"]);
    assert_eq!(receipt["events"], 2);

    let changed = commit_request("tx-lost", vec![put("alpha", "different")]);
    let (code, message) = observer.error(json!({"op": "commit", "request": changed}));
    assert_eq!(code, "request_conflict");
    assert!(!message.is_empty());

    let replay = observer.ok(json!({"op": "commit", "request": request}));
    assert_eq!(replay, receipt, "the original request remains replayable");

    let info = observer.ok(json!({"op": "info"}));
    assert_eq!(info["head"], 1);
    assert_eq!(info["events"], 2);
    let stats = observer.ok(json!({"op":"commit_stats"}));
    assert_eq!(stats["positions"], 1);
    assert_eq!(stats["replays"], 2);
    assert_eq!(stats["rejected"], 1);
    let cut = observer.ok(json!({"op": "pin", "branch": "main", "at": null}));
    assert_eq!(cut["sequence"], 1);

    let acked = observer.ok(json!({"op": "ack", "name": "live", "token": token}));
    assert_eq!(acked["acknowledged"], 1);

    assert!(graceful_shutdown(&mut observer));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}
