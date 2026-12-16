//! The opt-in grouped extent width, the batched parallel scrub and their two
//! accounting operations.
use super::*;

fn stripped(extra: &str) -> String {
    format!(
        r#"{{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"tier":{{"interval_ms":25,"paused":true}},"tier_code":true{extra}}}"#
    )
}

#[test]
fn readiness_reports_a_grouped_width_only_on_a_coded_binding() {
    let line = parse_ready(&stripped(r#","code_extent_ranges":5"#)).expect("grouped readiness");
    assert_eq!(line.code_extent_ranges, Some(5));
    let older = parse_ready(&stripped("")).expect("older operator");
    assert!(older.code_extent_ranges.is_none());
    let null = parse_ready(&stripped(r#","code_extent_ranges":null"#)).expect("null width");
    assert!(null.code_extent_ranges.is_none());
    for extra in [
        r#","code_extent_ranges":1"#,
        r#","code_extent_ranges":257"#,
        r#","code_extent_ranges":0"#,
        r#","code_extent_ranges":"5""#,
        r#","code_extent_ranges":5.5"#,
    ] {
        assert!(parse_ready(&stripped(extra)).is_err(), "{extra}");
    }
    let uncoded = r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"tier":{"interval_ms":25,"paused":true},"code_extent_ranges":5}"#;
    assert!(parse_ready(uncoded).is_err());
}

#[test]
fn readiness_reports_the_scrub_workers_only_as_a_bounded_pair() {
    let pair = parse_ready(&stripped(
        r#","code_scrub_ms":1,"code_scrub_batch":4,"code_scrub_lanes":2"#,
    ))
    .expect("bounded workers");
    assert_eq!(
        (pair.code_scrub_batch, pair.code_scrub_lanes),
        (Some(4), Some(2))
    );
    let single = parse_ready(&stripped(r#","code_scrub_ms":1"#)).expect("implicit defaults");
    assert_eq!(
        (single.code_scrub_batch, single.code_scrub_lanes),
        (None, None)
    );
    for extra in [
        r#","code_scrub_ms":1,"code_scrub_batch":4"#,
        r#","code_scrub_ms":1,"code_scrub_lanes":2"#,
        r#","code_scrub_ms":1,"code_scrub_batch":4,"code_scrub_lanes":5"#,
        r#","code_scrub_ms":1,"code_scrub_batch":0,"code_scrub_lanes":0"#,
        r#","code_scrub_ms":1,"code_scrub_batch":257,"code_scrub_lanes":1"#,
        r#","code_scrub_ms":1,"code_scrub_batch":8,"code_scrub_lanes":9"#,
        r#","code_scrub_ms":1,"code_scrub_batch":1,"code_scrub_lanes":1"#,
        r#","code_scrub_batch":4,"code_scrub_lanes":2"#,
        r#","code_scrub_ms":1,"code_scrub_batch":"4","code_scrub_lanes":2"#,
    ] {
        assert!(parse_ready(&stripped(extra)).is_err(), "{extra}");
    }
}

#[test]
fn the_requested_width_is_echoed_exactly_and_an_inherited_one_is_accepted() {
    assert!(accept_code_extent_ranges(Some(5), Some(5), true));
    assert!(!accept_code_extent_ranges(Some(5), None, true));
    assert!(!accept_code_extent_ranges(Some(5), Some(4), true));
    assert!(!accept_code_extent_ranges(Some(5), Some(5), false));
    assert!(accept_code_extent_ranges(None, None, true));
    assert!(accept_code_extent_ranges(None, Some(5), true));
    assert!(!accept_code_extent_ranges(None, Some(1), true));
    assert!(accept_code_extent_ranges(None, None, false));
    assert!(!accept_code_extent_ranges(None, Some(5), false));
    assert!(!accept_code_extent_ranges(Some(5), Some(5), false));
    assert!(extent_ranges(2) && extent_ranges(256));
    assert!(!extent_ranges(1) && !extent_ranges(257));
}

#[test]
fn the_batched_worker_counts_stay_implicit_until_they_change() {
    assert!(accept_code_scrub_workers(None, 1, 1, (None, None)));
    assert!(!accept_code_scrub_workers(None, 1, 1, (Some(1), Some(1))));
    assert!(!accept_code_scrub_workers(None, 2, 1, (None, None)));
    assert!(accept_code_scrub_workers(Some(1), 1, 1, (None, None)));
    assert!(!accept_code_scrub_workers(
        Some(1),
        1,
        1,
        (Some(1), Some(1))
    ));
    assert!(accept_code_scrub_workers(Some(1), 4, 2, (Some(4), Some(2))));
    assert!(!accept_code_scrub_workers(
        Some(1),
        4,
        2,
        (Some(4), Some(1))
    ));
    assert!(!accept_code_scrub_workers(Some(1), 4, 2, (None, None)));
    assert!(!accept_code_scrub_workers(Some(1), 4, 2, (Some(4), None)));
    assert!(!accept_code_scrub_workers(Some(1), 0, 1, (None, None)));
    assert!(!accept_code_scrub_workers(
        Some(1),
        9,
        9,
        (Some(9), Some(9))
    ));
    assert!(scrub_batch(1) && scrub_batch(256) && !scrub_batch(0));
    assert!(scrub_lanes(8, 8) && scrub_lanes(2, 2) && !scrub_lanes(2, 3));
}

#[test]
fn code_extents_rpc_uses_the_documented_op() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(
        server,
        r#"{"v":1,"result":{"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"head":16,"external_through":16,"external_ranges":16,"external_bytes":9000,"width":5,"durable":true,"extents":4,"files":16,"coded_bytes":18000,"marker_bytes":64,"reference_bytes":1216}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let value = connection.code_extents().expect("extent layout");
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["op"], json!("code_extents"));
    assert_eq!(value["width"], json!(5));
    assert_eq!(value["extents"], json!(4));
}

#[test]
fn code_workers_rpc_uses_the_documented_op() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(
        server,
        r#"{"v":1,"result":{"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"head":16,"transfers":4,"max_transfer_ranges":5,"max_transfer_bytes":4096,"scrub_batch":2,"scrub_lanes":2,"turns":8,"units":16,"max_batch_units":2,"max_live_lanes":2,"max_batch_bytes":2048,"scrub_us":40,"max_scrub_us":9}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let value = connection.code_workers().expect("worker billing");
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["op"], json!("code_workers"));
    assert_eq!(value["transfers"], json!(4));
    assert_eq!(value["scrub_lanes"], json!(2));
}
