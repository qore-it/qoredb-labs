use crate::harness::*;
use crate::wire::*;

use std::time::Duration;

use serde_json::json;

#[test]
fn malformed_unknown_and_oversize_frames_are_refused() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("service.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket));

    let mut client = Client::connect(&socket).expect("connect");
    client
        .write_frame(b"{not json")
        .expect("write malformed frame");
    assert_refused_or_closed(&mut client, "malformed JSON");
    drop(client);
    assert_alive(&socket);

    let mut client = Client::connect(&socket).expect("connect");
    let (code, message) = client.error(json!({"op": "no_such_operation"}));
    assert!(!code.is_empty(), "unknown op error code is empty");
    assert!(!message.is_empty(), "unknown op error message is empty");
    drop(client);
    assert_alive(&socket);

    let mut client = Client::connect(&socket).expect("connect");
    client
        .send_raw(&json!({"v": 2, "request": {"op": "info"}}))
        .expect("write wrong version");
    assert_refused_or_closed(&mut client, "wrong protocol version");
    drop(client);
    assert_alive(&socket);

    let mut client = Client::connect(&socket).expect("connect");
    client
        .send_raw(&json!({"v": 1}))
        .expect("write missing request");
    assert_refused_or_closed(&mut client, "missing request");
    drop(client);
    assert_alive(&socket);

    let mut client = Client::connect(&socket).expect("connect");
    client.write_declared_len(0).expect("write empty frame");
    assert_refused_or_closed(&mut client, "zero length frame");
    drop(client);
    assert_alive(&socket);

    let mut client = Client::connect_with(&socket, Duration::from_secs(5), Duration::from_secs(5))
        .expect("connect");
    client
        .write_declared_len(MAX_REQUEST_BYTES + 1)
        .expect("write oversized length header");
    assert_refused_or_closed(&mut client, "oversized frame");
    drop(client);
    assert_alive(&socket);

    let mut client = Client::connect(&socket).expect("connect");
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

#[test]
fn invalid_utf8_is_refused_without_fataling_serve() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("service.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket));

    let mut client = Client::connect(&socket).expect("connect");
    client
        .write_frame(b"\xff\xfe")
        .expect("write invalid bytes");
    match client.read_reply() {
        Ok(Reply::Error { code, message }) => {
            assert!(!code.is_empty());
            assert!(!message.is_empty());
        }
        Err(error) if is_closed(&error) => {}
        other => panic!("invalid bytes must be refused, got {other:?}"),
    }
    drop(client);

    assert!(server.is_running(), "invalid bytes must not stop serve");
    let mut fresh = connect_ready(&socket, Duration::from_secs(10));
    assert_eq!(fresh.ok(info_request())["head"], 0);
    let receipt = fresh.ok(commit("tx-after-bad-frame", vec![put("a", "one")]));
    assert_eq!(receipt["sequence"], 1);

    assert!(graceful_shutdown(&mut fresh));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

#[test]
fn a_request_at_the_nine_mib_limit_is_accepted() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("service.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket));

    let mut body = serde_json::to_vec(&json!({"v": 1, "request": {"op": "info"}}))
        .expect("encode info request");
    body.resize(MAX_REQUEST_BYTES as usize, b' ');
    let mut client =
        Client::connect_with(&socket, Duration::from_secs(30), Duration::from_secs(30))
            .expect("connect");
    client
        .write_frame(&body)
        .expect("write a limit-sized frame");
    let info = client.read_reply().expect("read info").into_result();
    assert_eq!(info["head"], 0);
    assert_store_id(&info["store_id"]);

    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

#[test]
fn a_stalled_truncated_frame_hits_the_idle_deadline() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("service.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket).idle_ms(500));

    let mut client = Client::connect_with(&socket, Duration::from_secs(5), Duration::from_secs(5))
        .expect("connect");
    client
        .write_declared_len(64)
        .expect("write length for a truncated body");
    client
        .write_bytes(b"{\"v\":1")
        .expect("write truncated body");

    match client.read_reply() {
        Ok(Reply::Error { code, message }) => {
            assert!(!code.is_empty());
            assert!(!message.is_empty());
        }
        Ok(Reply::Result(value)) => panic!("truncated frame produced result {value}"),
        Err(error) => assert!(
            is_closed(&error),
            "a stalled partial frame must be closed, got {error}"
        ),
    }
    drop(client);

    assert!(server.is_running(), "a truncated frame must not stop serve");
    let mut client = connect_ready(&socket, Duration::from_secs(10));
    assert_eq!(client.ok(info_request())["head"], 0);
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}
