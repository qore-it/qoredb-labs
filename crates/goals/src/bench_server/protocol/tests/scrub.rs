//! The requested scrub interval and the two scrub operations.
use super::*;

fn member(checked: u64, read_bytes: u64) -> Value {
    json!({
        "checked": checked,
        "missing": 0,
        "damaged": 0,
        "created": 0,
        "repaired": 0,
        "read_bytes": read_bytes,
        "written_bytes": 0,
        "readback_bytes": 0,
    })
}

fn work(scanned: u64, slot: usize) -> Value {
    let members: Vec<Value> = (0..8)
        .map(|index| {
            if index == slot {
                member(scanned, 50 * scanned)
            } else {
                member(0, 0)
            }
        })
        .collect();
    json!({
        "scanned_ranges": scanned,
        "shard_bytes": 50 * scanned,
        "record_bytes": 76 * scanned,
        "route_bytes": 156 * scanned,
        "pair_checks": scanned,
        "pair_rejections": 0,
        "members": members,
        "work_us": scanned,
        "max_work_us": u64::from(scanned > 0),
    })
}

fn scrub(phase: &str, passes: u64, scanned: u64) -> Value {
    json!({
        "store_id": [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
        "head": 16,
        "external_through": 16,
        "external_ranges": 16,
        "external_bytes": 4096,
        "interval_ms": 1,
        "phase": phase,
        "held_group": null,
        "target_through": 16,
        "target_ranges": 16,
        "through": 16,
        "ranges": 16,
        "passes": passes,
        "verified_through": 16,
        "verified_ranges": 16,
        "work": work(scanned, 2),
        "return_work": work(0, 0),
    })
}

#[test]
fn readiness_reports_the_scrub_interval_only_when_requested() {
    let coded = |extra: &str| {
        format!(
            r#"{{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"tier":{{"interval_ms":25,"paused":true}},"tier_code":true{extra}}}"#
        )
    };
    let line = parse_ready(&coded(r#","code_scrub_ms":60000"#)).expect("scrub readiness");
    assert_eq!(line.code_scrub_ms, Some(60_000));
    let older = parse_ready(&coded("")).expect("unrequested readiness");
    assert!(older.code_scrub_ms.is_none());
    let null = parse_ready(&coded(r#","code_scrub_ms":null"#)).expect("null interval");
    assert!(null.code_scrub_ms.is_none());
    for extra in [
        r#","code_scrub_ms":0"#,
        r#","code_scrub_ms":60001"#,
        r#","code_scrub_ms":"1""#,
        r#","code_scrub_ms":1.5"#,
    ] {
        assert!(parse_ready(&coded(extra)).is_err(), "{extra}");
    }
    let uncoded = |extra: &str| {
        format!(
            r#"{{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"tier":{{"interval_ms":25,"paused":true}}{extra}}}"#
        )
    };
    assert!(parse_ready(&uncoded(r#","code_scrub_ms":1"#)).is_err());
}

#[test]
fn the_requested_interval_must_be_echoed_exactly() {
    assert!(accept_code_scrub(Some(1), Some(1)));
    assert!(accept_code_scrub(Some(60_000), Some(60_000)));
    assert!(!accept_code_scrub(Some(1), None));
    assert!(!accept_code_scrub(Some(1), Some(2)));
    assert!(accept_code_scrub(None, None));
    assert!(!accept_code_scrub(None, Some(1)));
    assert!(scrub_interval(1) && scrub_interval(60_000));
    assert!(!scrub_interval(0) && !scrub_interval(60_001));
}

#[test]
fn code_scrub_rpc_uses_the_documented_op() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let body = format!(r#"{{"v":1,"result":{}}}"#, scrub("scanning", 1, 0));
    let handle: std::thread::JoinHandle<Value> = std::thread::spawn(move || {
        let mut header = [0u8; 4];
        let mut stream = server;
        stream.read_exact(&mut header).expect("request header");
        let mut request = vec![0u8; u32::from_be_bytes(header) as usize];
        stream.read_exact(&mut request).expect("request body");
        stream.write_all(&frame(&body)).expect("reply write");
        serde_json::from_slice(&request).expect("request JSON")
    });
    let mut connection = Connection::from_stream(client).expect("connection");
    let value = connection.code_scrub().expect("scrub status");
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["op"], json!("code_scrub"));
    assert_eq!(value["phase"], json!("scanning"));
    assert_eq!(value["head"], json!(16));
}

#[test]
fn code_scrub_return_sends_the_group_and_decodes_the_answer() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(server, r#"{"v":1,"result":true}"#);
    let mut connection = Connection::from_stream(client).expect("connection");
    assert!(connection.code_scrub_return(3).expect("admitted"));
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["op"], json!("code_scrub_return"));
    assert_eq!(sent["request"]["group"], json!(3));

    let (client, server) = UnixStream::pair().expect("socket pair");
    let _handle = reply(server, r#"{"v":1,"result":false}"#);
    let mut connection = Connection::from_stream(client).expect("connection");
    assert!(!connection.code_scrub_return(0).expect("refused"));

    let (client, server) = UnixStream::pair().expect("socket pair");
    let _handle = reply(
        server,
        r#"{"v":1,"error":{"code":"invalid_request","message":"not waiting for this coded group"}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let error = connection
        .code_scrub_return(1)
        .expect_err("a refused return must be an error");
    assert!(error.to_string().contains("not waiting"), "{error}");
}

#[test]
fn the_handler_shape_helper_agrees_with_the_documented_fields() {
    let status = scrub("scanning", 1, 0);
    assert_eq!(status.as_object().map(|o| o.len()), Some(17));
    assert_eq!(status["work"]["members"].as_array().map(Vec::len), Some(8));
    assert_eq!(work(2, 2)["members"][2]["checked"], json!(2));
}
