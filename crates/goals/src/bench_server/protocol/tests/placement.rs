use super::*;

#[test]
fn readiness_reports_a_coded_placement_only_on_a_coded_binding() {
    for mode in ["digest", "cycle", "balanced", "online", "window"] {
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
        r#","tier_code":true,"code_placement":"Online""#,
        r#","tier_code":true,"code_placement":"windowed""#,
    ] {
        assert!(parse_ready(&tier_ready(extra)).is_err(), "{extra}");
    }
}

#[test]
fn the_two_masked_modes_need_their_own_echo_on_a_coded_binding() {
    for mode in ["online", "window"] {
        assert!(code_placement_mode(mode));
        assert!(accept_code_placement(Some(mode), Some(mode), true));
        assert!(!accept_code_placement(Some(mode), None, true));
        assert!(!accept_code_placement(Some(mode), Some("cycle"), true));
        assert!(!accept_code_placement(Some(mode), Some(mode), false));
        assert!(accept_code_placement(None, Some(mode), true));
    }
    assert!(!code_placement_mode("masked"));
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

#[test]
fn code_window_rpc_uses_the_documented_op() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(
        server,
        r#"{"v":1,"result":{"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"head":16,"external_through":16,"external_ranges":16,"mode":"window","limit":9,"decisions":16,"visible_ranges":108,"preview_ranges":15,"preview_bytes":10600,"max_visible":9,"max_backlog":16,"edits":4,"planning_us":31,"max_planning_us":9,"last_visible":1,"last_mask":7}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let value = connection.code_window().expect("window status");
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["op"], json!("code_window"));
    assert_eq!(value["limit"], json!(9));
    assert_eq!(value["last_mask"], json!(7));
}
