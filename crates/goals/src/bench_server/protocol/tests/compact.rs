use super::*;

#[test]
fn readiness_reports_the_compact_opt_in_or_tolerates_older_lines() {
    let base = |extra: &str| {
        format!(
            r#"{{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"partition":{{"rows":3,"hot_rows":0,"interval_ms":2}}{extra}}}"#
        )
    };
    let line = parse_ready(&base(r#","compact_frames":true"#)).expect("compact readiness");
    assert_eq!(line.compact_frames, Some(true));
    assert!(accept_compact(true, line.compact_frames));
    assert!(!accept_compact(false, line.compact_frames));
    let older = parse_ready(&base("")).expect("older operator");
    assert!(older.compact_frames.is_none());
    assert!(accept_compact(false, older.compact_frames));
    assert!(!accept_compact(true, older.compact_frames));
    let null = parse_ready(&base(r#","compact_frames":null"#)).expect("disabled");
    assert!(null.compact_frames.is_none());
    let unbound = r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"compact_frames":true}"#;
    assert!(parse_ready(unbound).is_err());
    assert!(parse_ready(&base(r#","compact_frames":"yes""#)).is_err());
}

#[test]
fn compaction_rpc_uses_the_documented_op() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(
        server,
        r#"{"v":1,"result":{"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"head":12,"through":12,"enabled":true,"compact_layout":true,"batches":1,"transactions":12,"compacted":12,"preserved":0,"input_bytes":960,"output_bytes":600,"saved_bytes":360}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let value = connection.compaction().expect("compaction");
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["op"], json!("compaction"));
    assert_eq!(value["saved_bytes"], json!(360));
    assert_eq!(value["compact_layout"], json!(true));
}
