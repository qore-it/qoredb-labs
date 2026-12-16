use super::*;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;

mod proofs;

fn frame(text: &str) -> Vec<u8> {
    let body = text.as_bytes();
    let mut bytes = (body.len() as u32).to_be_bytes().to_vec();
    bytes.extend_from_slice(body);
    bytes
}

fn reply(mut stream: UnixStream, body: &'static str) -> std::thread::JoinHandle<Value> {
    std::thread::spawn(move || {
        let mut header = [0u8; 4];
        stream.read_exact(&mut header).expect("request header");
        let mut request = vec![0u8; u32::from_be_bytes(header) as usize];
        stream.read_exact(&mut request).expect("request body");
        stream.write_all(&frame(body)).expect("reply write");
        serde_json::from_slice(&request).expect("request JSON")
    })
}

#[test]
fn commit_request_matches_the_documented_envelope() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(
        server,
        r#"{"v":1,"result":{"store_id":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],"sequence":7,"events":1}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let request = CommitRequest {
        request_id: "r1".into(),
        mutations: vec![Mutation {
            entity: "a".into(),
            event_time: None,
            operation: Operation::Put {
                payload: "value".into(),
            },
        }],
    };
    let receipt = connection.commit(&request).expect("receipt");
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["v"], json!(1));
    assert_eq!(sent["request"]["op"], json!("commit"));
    assert_eq!(
        sent["request"]["request"]["mutations"][0]["operation"]["kind"],
        json!("put")
    );
    assert_eq!(
        sent["request"]["request"]["mutations"][0]["event_time"],
        json!(null)
    );
    assert_eq!(receipt.sequence, 7);
    assert_eq!(receipt.events, 1);
    assert_eq!(receipt.store_id.hex(), "0102030405060708090a0b0c0d0e0f10");
}

#[test]
fn pin_sends_a_null_at_for_the_current_head() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(
        server,
        r#"{"v":1,"result":{"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"branch":"main","branch_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"sequence":3}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let cut = connection.pin(None).expect("cut");
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["branch"], json!("main"));
    assert_eq!(sent["request"]["at"], json!(null));
    assert_eq!(cut.sequence, 3);
}

#[test]
fn point_null_and_shutdown_true_decode() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(server, r#"{"v":1,"result":null}"#);
    let mut connection = Connection::from_stream(client).expect("connection");
    let cut = BranchCut {
        store_id: StoreId([0; 16]),
        branch: "main".into(),
        branch_id: StoreId([0; 16]),
        sequence: 0,
    };
    assert!(connection.point(&cut, "a").expect("point").is_none());
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["selector"], json!("latest"));

    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(server, r#"{"v":1,"result":true}"#);
    let mut connection = Connection::from_stream(client).expect("connection");
    assert!(connection.shutdown().expect("shutdown"));
    assert_eq!(
        handle.join().expect("server thread")["request"]["op"],
        json!("shutdown")
    );
}

#[test]
fn feed_uses_the_required_limits_and_decodes_a_page() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(
        server,
        r#"{"v":1,"result":{"cut":{"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"branch":"main","branch_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"sequence":0},"items":[],"next":null,"examined":0,"decoded_bytes":0}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let page = connection
        .feed(
            &BranchCut {
                store_id: StoreId([0; 16]),
                branch: "main".into(),
                branch_id: StoreId([0; 16]),
                sequence: 0,
            },
            0,
        )
        .expect("page");
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["limits"]["rows"], json!(PAGE_ROWS));
    assert_eq!(sent["request"]["limits"]["bytes"], json!(PAGE_BYTES));
    assert_eq!(sent["request"]["limits"]["examined"], json!(PAGE_EXAMINED));
    assert_eq!(sent["request"]["after"], json!(0));
    assert!(page.items.is_empty());
    assert!(page.next.is_none());
}

#[test]
fn service_errors_are_propagated_with_code_and_message() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let _handle = reply(
        server,
        r#"{"v":1,"error":{"code":"invalid_request","message":"bad cut"}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let error = connection.info().expect_err("error");
    let text = error.to_string();
    assert!(text.contains("invalid_request"), "{text}");
    assert!(text.contains("bad cut"), "{text}");
}

#[test]
fn malformed_replies_are_rejected() {
    for body in [
        r#"{"v":2,"result":null}"#,
        r#"{"v":1,"result":null,"error":{"code":"x","message":"y"}}"#,
        r#"{"v":1}"#,
        r#"{"v":1,"truncated":"#,
        r#"{"v":1,"result":null} trailing"#,
    ] {
        let (client, server) = UnixStream::pair().expect("socket pair");
        let _handle = reply(server, body);
        let mut connection = Connection::from_stream(client).expect("connection");
        assert!(connection.info().is_err(), "body {body} must be rejected");
    }
}

#[test]
fn readiness_requires_ready_and_version_one() {
    let ready = parse_ready(
        r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"socket":"x","serial":false,"max_clients":4}"#,
    )
    .expect("readiness");
    assert_eq!(ready.store_id.hex(), "00000000000000000000000000000001");
    assert!(
        parse_ready(r#"{"ready":false,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]}"#)
            .is_err()
    );
    assert!(
        parse_ready(r#"{"ready":true,"v":2,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]}"#)
            .is_err()
    );
    assert!(parse_ready(r#"{"ready":true}"#).is_err());
    assert!(parse_ready("").is_err());
}

#[test]
fn readiness_reports_partition_options_and_accepts_older_lines() {
    let line = parse_ready(
        r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"partition":{"rows":3,"hot_rows":6,"interval_ms":2}}"#,
    )
    .expect("readiness");
    assert_eq!(
        line.partition,
        Some(Partition {
            rows: 3,
            hot_rows: 6,
            interval_ms: 2
        })
    );
    let older = parse_ready(
        r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,2],"serial":false,"max_clients":4}"#,
    )
    .expect("older readiness");
    assert!(older.partition.is_none());
    assert!(older.tier.is_none());
    let disabled = parse_ready(
        r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,3],"serial":false,"max_clients":4,"partition":null}"#,
    )
    .expect("disabled readiness");
    assert!(disabled.partition.is_none());
    assert!(
        parse_ready(
            r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"serial":false,"max_clients":4,"partition":{"rows":"3","hot_rows":6,"interval_ms":2}}"#
        )
        .is_err()
    );
}

#[test]
fn partition_options_use_the_documented_flat_shape() {
    let partition = Partition {
        rows: 8,
        hot_rows: 128,
        interval_ms: 25,
    };
    assert_eq!(
        serde_json::to_value(&partition).expect("json"),
        json!({"rows": 8, "hot_rows": 128, "interval_ms": 25})
    );
    assert!(
        serde_json::from_value::<Partition>(
            json!({"rows": 8, "hot_rows": 128, "interval_ms": 25, "mode": "auto"})
        )
        .is_err()
    );
}

#[test]
fn readiness_reports_the_tier_object_or_absence() {
    let line = parse_ready(
        r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"tier":{"interval_ms":60000,"paused":true}}"#,
    )
    .expect("tier readiness");
    assert_eq!(
        line.tier,
        Some(Tier {
            interval_ms: 60_000,
            paused: true
        })
    );
    let absent = parse_ready(
        r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4}"#,
    )
    .expect("older readiness");
    assert!(absent.tier.is_none());
    let null = parse_ready(
        r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"tier":null}"#,
    )
    .expect("disabled readiness");
    assert!(null.tier.is_none());
    for tier in [
        r#"{"interval_ms":0,"paused":false}"#,
        r#"{"interval_ms":60001,"paused":false}"#,
        r#"{"interval_ms":25,"paused":"no"}"#,
        r#"{"interval_ms":25}"#,
        r#"{"interval_ms":25,"paused":false,"rows":3}"#,
    ] {
        let text = format!(
            r#"{{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"tier":{tier}}}"#
        );
        assert!(parse_ready(&text).is_err(), "tier {tier} must be rejected");
    }
}

#[test]
fn tier_options_use_the_documented_flat_shape() {
    let tier = Tier {
        interval_ms: 25,
        paused: false,
    };
    assert_eq!(
        serde_json::to_value(tier).expect("json"),
        json!({"interval_ms": 25, "paused": false})
    );
    assert!(
        serde_json::from_value::<Tier>(json!({"interval_ms": 25, "paused": false, "dir": "x"}))
            .is_err()
    );
}

fn tier_ready(extra: &str) -> String {
    format!(
        r#"{{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"tier":{{"interval_ms":25,"paused":false}}{extra}}}"#
    )
}

#[test]
fn readiness_reports_the_tier_read_mode_or_tolerates_an_older_operator() {
    let base = tier_ready;
    for mode in ["whole", "frame"] {
        let line = parse_ready(&base(&format!(r#","tier_read":"{mode}""#))).expect("mode");
        assert_eq!(line.tier_read.as_deref(), Some(mode));
    }
    let older = parse_ready(&base("")).expect("older operator");
    assert!(older.tier_read.is_none());
    let tier = Some(&Tier::default());
    assert!(accept_readiness(&older, tier, None, None, None));
    assert!(!accept_readiness(&older, tier, Some("auto"), None, None));
    for extra in [
        r#","tier_read":"auto""#,
        r#","tier_read":"auto","tier_cache_bytes":0"#,
        r#","tier_read":"auto","tier_cache_bytes":16777217"#,
        r#","tier_read":"frame","tier_cache_bytes":1"#,
        r#","tier_cache_bytes":300"#,
    ] {
        assert!(parse_ready(&base(extra)).is_err());
    }
    let auto = parse_ready(&base(r#","tier_read":"auto","tier_cache_bytes":1048576"#)).unwrap();
    assert!(accept_readiness(&auto, tier, Some("auto"), None, None));
    assert!(!accept_readiness(
        &auto,
        tier,
        Some("auto"),
        Some(300),
        None
    ));
    assert!(!accept_readiness(&auto, tier, None, None, None));
    assert!(!accept_readiness(&auto, None, Some("auto"), None, None));
    let null = parse_ready(&base(r#","tier_read":null"#)).expect("null mode");
    assert!(null.tier_read.is_none());
    assert!(parse_ready(&base(r#","tier_read":"mixed""#)).is_err());
    assert!(parse_ready(&base(r#","tier_read":"frame""#)).is_ok());
    let unbound = |extra: &str| {
        format!(
            r#"{{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4{extra}}}"#
        )
    };
    assert!(parse_ready(&unbound(r#","tier_read":"frame""#)).is_err());
    assert!(parse_ready(&unbound(r#","tier_read":"whole""#)).is_err());
    assert!(parse_ready(&unbound(r#","tier_read":null"#)).is_ok());
}

#[test]
fn startup_echo_accepts_only_the_requested_or_older_default_mode() {
    assert!(accept_tier_read(Some("frame"), Some("frame")));
    assert!(!accept_tier_read(Some("frame"), Some("whole")));
    assert!(!accept_tier_read(Some("frame"), None));
    assert!(accept_tier_read(Some("whole"), Some("whole")));
    assert!(accept_tier_read(None, Some("whole")));
    assert!(accept_tier_read(None, None));
    assert!(!accept_tier_read(None, Some("frame")));
}

#[test]
fn tier_reads_rpc_uses_the_documented_op() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(
        server,
        r#"{"v":1,"result":{"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"head":12,"external_through":12,"external_ranges":4,"through":12,"ranges":4,"proof_bytes":592,"mode":"frame","pending":false,"built_ranges":4,"built_transactions":12,"backfill_bytes":100,"prepare_us":1,"writer_us":2,"max_writer_us":2,"frame_reads":1,"frame_bytes":40,"whole_reads":1,"whole_bytes":100}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let value = connection.tier_reads().expect("frame accounting");
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["op"], json!("tier_reads"));
    assert_eq!(value["proof_bytes"], json!(592));
    assert_eq!(value["mode"], json!("frame"));
}

#[test]
fn tier_rpc_returns_the_flat_documented_object() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(
        server,
        r#"{"v":1,"result":{"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"head":12,"sealed_through":12,"sealed_partitions":4,"through":3,"partitions":1,"frame_bytes":900,"directory_bytes":368,"file_bytes":1268,"locator_bytes":76,"options":{"interval_ms":25,"paused":false},"pending":true,"moves":1,"moved_transactions":3,"written_bytes":900,"reused_bytes":80,"prepare_us":4,"writer_us":40,"max_writer_us":40}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let value = connection.tier().expect("tier status");
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["op"], json!("tier"));
    assert_eq!(value["through"], json!(3));
    assert_eq!(value["locator_bytes"], json!(76));
    assert_eq!(value["options"], json!({"interval_ms":25,"paused":false}));
}

#[test]
fn readiness_reports_the_mirror_object_or_absence() {
    let base = tier_ready;
    let line = parse_ready(&base(
        r#","mirror":{"interval_ms":60000,"max_bytes":18446744073709551615}"#,
    ))
    .expect("mirror readiness");
    let m = line.mirror.unwrap();
    assert_eq!((m.interval_ms, m.max_bytes), (60_000, u64::MAX));
    let older = parse_ready(&base("")).expect("older operator");
    assert!(older.mirror.is_none());
    let null = parse_ready(&base(r#","mirror":null"#)).expect("disabled mirror");
    assert!(null.mirror.is_none());
    for mirror in [
        r#"{"interval_ms":0,"max_bytes":1}"#,
        r#"{"interval_ms":60001,"max_bytes":1}"#,
        r#"{"interval_ms":1000,"max_bytes":0}"#,
        r#"{"interval_ms":1000}"#,
        r#"{"interval_ms":1000,"max_bytes":1,"dir":"x"}"#,
    ] {
        let text = base(&format!(r#","mirror":{mirror}"#));
        assert!(
            parse_ready(&text).is_err(),
            "mirror {mirror} must be rejected"
        );
    }
    let unbound: String = r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"mirror":{"interval_ms":1000,"max_bytes":1}}"#.to_string();
    assert!(parse_ready(&unbound).is_err());
}

#[test]
fn mirror_options_use_the_documented_flat_shape_and_defaults() {
    let mirror = Mirror::default();
    assert_eq!(mirror.interval_ms, 1_000);
    assert_eq!(mirror.max_bytes, u64::MAX);
    assert_eq!(
        serde_json::to_value(mirror).expect("json"),
        json!({"interval_ms": 1000, "max_bytes": 18446744073709551615u64})
    );
    assert!(
        serde_json::from_value::<Mirror>(json!({"interval_ms": 1000, "max_bytes": 1, "dir": "x"}))
            .is_err()
    );
    assert_eq!(MirrorOptions::default().effective(), mirror);
    let set = MirrorOptions {
        interval_ms: Some(25),
        max_bytes: Some(300),
    };
    assert_eq!(
        set.effective(),
        Mirror {
            interval_ms: 25,
            max_bytes: 300
        }
    );
    let valid = |interval_ms: u64, max_bytes: u64| {
        MirrorOptions {
            interval_ms: Some(interval_ms),
            max_bytes: Some(max_bytes),
        }
        .validate()
    };
    assert!(valid(25, 300) && valid(1, 1) && valid(60_000, u64::MAX));
    assert!(!valid(0, 1) && !valid(60_001, 1) && !valid(25, 0));
}

#[test]
fn startup_echo_requires_an_explicit_mirror_and_refuses_an_older_line() {
    let mirror = Mirror {
        interval_ms: 25,
        max_bytes: 300,
    };
    assert!(accept_mirror(Some(&mirror), Some(&mirror)));
    assert!(!accept_mirror(Some(&mirror), None));
    assert!(!accept_mirror(Some(&mirror), Some(&Mirror::default())));
    assert!(accept_mirror(None, None));
    assert!(!accept_mirror(None, Some(&mirror)));
    let older = parse_ready(&tier_ready("")).expect("older operator");
    let tier = Some(&Tier::default());
    assert!(!accept_readiness(&older, tier, None, None, Some(&mirror)));
    assert!(accept_readiness(&older, tier, None, None, None));
    let echoed = parse_ready(&tier_ready(&format!(r#","mirror":{}"#, json!(mirror))))
        .expect("mirror readiness");
    assert!(accept_readiness(&echoed, tier, None, None, Some(&mirror)));
    assert!(!accept_readiness(&echoed, tier, None, None, None));
}

#[test]
fn tier_mirror_rpc_uses_the_documented_op() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(
        server,
        r#"{"v":1,"result":{"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"head":12,"external_through":12,"external_ranges":4,"external_bytes":900,"options":{"interval_ms":1000,"max_bytes":18446744073709551615},"through":12,"ranges":4,"bytes":900,"passes":1,"pending":false,"limited":false,"checked_ranges":4,"primary_read_bytes":900,"mirror_read_bytes":900,"written_bytes":900,"created":4,"repaired_primary":0,"repaired_mirror":0,"work_us":10,"max_work_us":10}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let value = connection.tier_mirror().expect("mirror status");
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["op"], json!("tier_mirror"));
    assert_eq!(value["created"], json!(4));
    assert_eq!(value["through"], json!(12));
}

mod code;
mod compact;
mod extent;
mod packing;
mod placement;
mod pool;
mod scrub;

#[test]
fn oversized_reply_headers_are_rejected_before_allocation() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    std::thread::spawn(move || {
        let mut header = [0u8; 4];
        let mut sink = &server;
        sink.read_exact(&mut header).expect("request header");
        let mut request = vec![0u8; u32::from_be_bytes(header) as usize];
        sink.read_exact(&mut request).expect("request body");
        let _ = sink.write_all(&((MAX_RESPONSE_BYTES + 1) as u32).to_be_bytes());
    });
    let mut connection = Connection::from_stream(client).expect("connection");
    let error = connection.info().expect_err("oversized reply");
    assert!(error.to_string().contains("reply length"), "{error}");
}
