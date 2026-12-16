use super::*;

#[test]
fn readiness_reports_a_coded_placement_only_on_a_coded_binding() {
    for mode in ["digest", "cycle", "balanced"] {
        let line = parse_ready(&tier_ready(&format!(
            r#","tier_code":true,"code_placement":"{mode}""#
        )))
        .expect("coded placement readiness");
        assert_eq!(line.code_placement.as_deref(), Some(mode));
    }
    let older = parse_ready(&tier_ready(r#","tier_code":true"#)).expect("older operator");
    assert!(older.code_placement.is_none());
    let control = parse_ready(&tier_ready("")).expect("uncoded control");
    assert!(control.code_placement.is_none());
    for extra in [
        r#","code_placement":"cycle""#,
        r#","tier_code":false,"code_placement":"cycle""#,
        r#","tier_code":true,"code_placement":"wide""#,
        r#","tier_code":true,"code_placement":7"#,
    ] {
        assert!(parse_ready(&tier_ready(extra)).is_err(), "{extra}");
    }
}

#[test]
fn startup_echo_accepts_an_inherited_policy_only_on_a_coded_binding() {
    assert!(accept_code_placement(Some("cycle"), Some("cycle"), true));
    assert!(!accept_code_placement(Some("cycle"), Some("digest"), true));
    assert!(!accept_code_placement(Some("cycle"), None, true));
    assert!(!accept_code_placement(Some("cycle"), Some("cycle"), false));
    assert!(accept_code_placement(None, Some("balanced"), true));
    assert!(accept_code_placement(None, None, true));
    assert!(!accept_code_placement(None, Some("cyclic"), true));
    assert!(accept_code_placement(None, None, false));
    assert!(!accept_code_placement(None, Some("digest"), false));
}

#[test]
fn code_placement_rpc_uses_the_documented_op() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(
        server,
        r#"{"v":1,"result":{"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"head":16,"external_through":16,"external_ranges":16,"external_bytes":9000,"enabled":true,"mode":"cycle","durable":true,"marker_bytes":108,"odd_ranges":3,"bucket_bytes":[1,2,3,4,5,6,7,8],"slot_bytes":[1,2,3,4,5,6,7,8],"peak_link_bytes":9}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let value = connection.code_placement().expect("placement status");
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["op"], json!("code_placement"));
    assert_eq!(value["mode"], json!("cycle"));
    assert_eq!(value["marker_bytes"], json!(108));
}
