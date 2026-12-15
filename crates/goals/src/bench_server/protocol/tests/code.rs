use super::*;

#[test]
fn readiness_reports_the_coded_flag_or_tolerates_an_older_operator() {
    let line = parse_ready(&tier_ready(r#","tier_code":true"#)).expect("coded readiness");
    assert_eq!(line.tier_code, Some(true));
    let older = parse_ready(&tier_ready("")).expect("older operator");
    assert!(older.tier_code.is_none());
    assert!(parse_ready(&tier_ready(r#","tier_code":false"#)).is_ok());
    let unbound = r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"tier_code":true}"#;
    assert!(parse_ready(unbound).is_err());
    for extra in [
        r#","tier_code":true,"tier_pool":true"#,
        r#","tier_code":true,"mirror":{"interval_ms":1,"max_bytes":1000}"#,
        r#","tier_code":"yes""#,
    ] {
        assert!(parse_ready(&tier_ready(extra)).is_err(), "{extra}");
    }
}

#[test]
fn startup_echo_requires_a_requested_coded_binding() {
    assert!(accept_switch(true, Some(true)));
    assert!(!accept_switch(true, None));
    assert!(!accept_switch(true, Some(false)));
    assert!(accept_switch(false, None));
    assert!(accept_switch(false, Some(false)));
    assert!(!accept_switch(false, Some(true)));
}

#[test]
fn tier_code_rpc_uses_the_documented_op() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(
        server,
        r#"{"v":1,"result":{"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"head":12,"external_through":12,"external_ranges":4,"external_bytes":900,"enabled":true,"available_mask":255,"shards":4,"shard_reads":2,"missing":0,"invalid_lengths":0,"pair_checks":1,"pair_rejections":0,"verified_reads":1,"read_bytes":900,"slot_read_bytes":[300,0,0,0,600,0,0,0],"created":48,"reused":0,"written_bytes":1800,"readback_bytes":1800}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let value = connection.tier_code().expect("coded status");
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["op"], json!("tier_code"));
    assert_eq!(value["shards"], json!(4));
    assert_eq!(value["slot_read_bytes"][4], json!(600));
}
