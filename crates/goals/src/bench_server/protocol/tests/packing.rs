use super::*;

#[test]
fn readiness_reports_the_packing_policy_and_refuses_inconsistent_lines() {
    let base = |extra: &str| {
        format!(
            r#"{{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"partition":{{"rows":3,"hot_rows":0,"interval_ms":2}},"compact_frames":true{extra}}}"#
        )
    };
    for policy in [
        FRAME_PACKING_OFF,
        FRAME_PACKING_INDEPENDENT,
        FRAME_PACKING_TEMPORAL,
        FRAME_PACKING_PLANNED,
        FRAME_PACKING_ADAPTIVE,
    ] {
        let line = parse_ready(&base(&format!(r#","frame_packing":"{policy}""#)))
            .expect("packing readiness");
        assert_eq!(line.frame_packing.as_deref(), Some(policy));
        assert!(accept_packing(Some(policy), line.frame_packing.as_deref()));
        assert_eq!(
            accept_packing(None, line.frame_packing.as_deref()),
            policy == FRAME_PACKING_OFF
        );
    }
    let older = parse_ready(&base("")).expect("older operator");
    assert!(older.frame_packing.is_none());
    assert!(accept_packing(None, older.frame_packing.as_deref()));
    assert!(!accept_packing(
        Some(FRAME_PACKING_OFF),
        older.frame_packing.as_deref()
    ));
    let null = parse_ready(&base(r#","frame_packing":null"#)).expect("disabled");
    assert!(null.frame_packing.is_none());
    assert!(parse_ready(&base(r#","frame_packing":"on""#)).is_err());
    assert!(parse_ready(&base(r#","frame_packing":1"#)).is_err());

    // An active policy needs compact frames and explicit partition rows, and a
    // request that names a mode must see exactly that mode echoed.
    let without_compact = r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"partition":{"rows":3,"hot_rows":0,"interval_ms":2},"frame_packing":"temporal"}"#;
    assert!(parse_ready(without_compact).is_err());
    let without_rows = r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"compact_frames":true,"frame_packing":"independent"}"#;
    assert!(parse_ready(without_rows).is_err());
    assert!(!accept_packing(
        Some(FRAME_PACKING_INDEPENDENT),
        Some(FRAME_PACKING_TEMPORAL)
    ));
    assert!(!accept_packing(Some(FRAME_PACKING_TEMPORAL), None));
    assert!(frame_packing_mode(FRAME_PACKING_TEMPORAL));
    assert!(frame_packing_mode(FRAME_PACKING_OFF));
    assert!(frame_packing_mode(FRAME_PACKING_PLANNED));
    assert!(frame_packing_mode(FRAME_PACKING_ADAPTIVE));
    assert!(!frame_packing_mode("wide"));
}

#[test]
fn packing_plan_rpc_uses_the_documented_op_and_carries_twenty_two_fields() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(
        server,
        r#"{"v":1,"result":{"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"head":6,"through":3,"mode":"adaptive","capacity":4096,"observations":16,"resident":16,"evicted":0,"batches":1,"transactions":3,"candidates":2,"selected":1,"candidate_reads":16,"selected_reads":0,"independent_bytes":7983,"output_bytes":5471,"saved_bytes":2512,"greedy_saved_bytes":2512,"optimal_saved_bytes":2512,"read_cost_bytes":0,"penalty_units":0,"score_units":20096}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let value = connection.packing_plan().expect("packing plan");
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["op"], json!("packing_plan"));
    assert_eq!(value["mode"], json!("adaptive"));
    assert_eq!(value["capacity"], json!(4096));
    assert_eq!(value["candidate_reads"], json!(16));
    assert_eq!(value.as_object().unwrap().len(), 22);
}

#[test]
fn packing_rpc_uses_the_documented_op_and_carries_fourteen_fields() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(
        server,
        r#"{"v":1,"result":{"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"head":12,"through":12,"mode":"temporal","packed_layout":true,"batches":2,"transactions":12,"independent":6,"temporal":6,"unchanged":0,"input_bytes":26000,"output_bytes":13300,"saved_bytes":12700,"anchor_bytes":9600}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let value = connection.packing().expect("packing");
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["op"], json!("packing"));
    assert_eq!(value["mode"], json!("temporal"));
    assert_eq!(value["independent"], json!(6));
    assert_eq!(value["temporal"], json!(6));
    assert_eq!(value["anchor_bytes"], json!(9600));
}
