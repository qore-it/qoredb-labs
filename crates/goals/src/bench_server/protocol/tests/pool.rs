use super::*;

#[test]
fn readiness_reports_the_pool_flag_or_tolerates_an_older_operator() {
    let line = parse_ready(&tier_ready(r#","tier_pool":true"#)).expect("pool readiness");
    assert_eq!(line.tier_pool, Some(true));
    let older = parse_ready(&tier_ready("")).expect("older operator");
    assert!(older.tier_pool.is_none());
    assert!(parse_ready(&tier_ready(r#","tier_pool":false"#)).is_ok());
    let unbound = r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"tier_pool":true}"#;
    assert!(parse_ready(unbound).is_err());
    assert!(
        parse_ready(&tier_ready(
            r#","tier_pool":true,"mirror":{"interval_ms":1,"max_bytes":1000}"#
        ))
        .is_err()
    );
}

#[test]
fn startup_echo_requires_a_requested_pool_and_refuses_an_older_line() {
    assert!(accept_switch(true, Some(true)));
    assert!(!accept_switch(true, None));
    assert!(!accept_switch(true, Some(false)));
    assert!(accept_switch(false, None));
    assert!(accept_switch(false, Some(false)));
    assert!(!accept_switch(false, Some(true)));
}

#[test]
fn tier_pool_rpc_uses_the_documented_op() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(
        server,
        r#"{"v":1,"result":{"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"head":12,"external_through":12,"external_ranges":4,"external_bytes":900,"enabled":true,"available_mask":255,"replicas":3,"read_attempts":2,"verified_reads":1,"missing":0,"corrupt":1,"failovers":1,"read_bytes":1800,"rejected_bytes":900,"created":12,"reused":0,"written_bytes":2700,"readback_bytes":2700}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let value = connection.tier_pool().expect("pool status");
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["op"], json!("tier_pool"));
    assert_eq!(value["available_mask"], json!(255));
    assert_eq!(value["failovers"], json!(1));
}
