//! Shared proof readiness and the documented `tier_proofs` RPC.
use super::*;

#[test]
fn shared_proof_readiness_is_exact_and_legacy_absence_is_unshared() {
    let base = |extra: &str| {
        format!(
            r#"{{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"tier":{{"interval_ms":25,"paused":true}},"tier_read":"frame"{extra}}}"#
        )
    };
    let shared = parse_ready(&base(r#","share_proofs":true"#)).expect("shared readiness");
    assert_eq!(shared.share_proofs, Some(true));
    let unshared = parse_ready(&base(r#","share_proofs":false"#)).expect("unshared readiness");
    assert_eq!(unshared.share_proofs, Some(false));
    let older = parse_ready(&base("")).expect("older operator");
    assert!(older.share_proofs.is_none());
    assert!(accept_share_proofs(true, Some(true)));
    assert!(!accept_share_proofs(true, None));
    assert!(!accept_share_proofs(true, Some(false)));
    assert!(accept_share_proofs(false, None));
    assert!(accept_share_proofs(false, Some(false)));
    assert!(!accept_share_proofs(false, Some(true)));
    assert!(parse_ready(&base(r#","share_proofs":null"#)).is_ok());
    assert!(parse_ready(&base(r#","share_proofs":"yes""#)).is_err());
    let unbound = |extra: &str| {
        format!(
            r#"{{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4{extra}}}"#
        )
    };
    assert!(parse_ready(&unbound(r#","share_proofs":true"#)).is_err());
    assert!(parse_ready(&unbound(r#","share_proofs":false"#)).is_ok());
    for mode in ["whole", "auto"] {
        let text = format!(
            r#"{{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"tier":{{"interval_ms":25,"paused":true}},"tier_read":"{mode}","tier_cache_bytes":1048576,"share_proofs":true}}"#
        );
        let parsed = parse_ready(&text);
        if mode == "whole" {
            assert!(parsed.is_err(), "whole reads cannot share proofs");
        } else {
            assert!(parsed.is_ok(), "auto reads accept shared proofs");
        }
    }
}

#[test]
fn tier_proofs_rpc_uses_the_documented_op() {
    let (client, server) = UnixStream::pair().expect("socket pair");
    let handle = reply(
        server,
        r#"{"v":1,"result":{"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"head":6,"through":3,"mode":"frame","shared":true,"catalog_lookups":1,"catalog_bytes":224,"cache_lookups":0,"cache_bytes":0,"frame_reads":2,"frame_bytes":300,"anchor_reads":1,"anchor_bytes":120,"reuses":1,"reused_bytes":120}}"#,
    );
    let mut connection = Connection::from_stream(client).expect("connection");
    let value = connection.tier_proofs().expect("proof counters");
    let sent = handle.join().expect("server thread");
    assert_eq!(sent["request"]["op"], json!("tier_proofs"));
    assert_eq!(value["catalog_bytes"], json!(224));
    assert_eq!(value["shared"], json!(true));
    assert_eq!(value["reuses"], json!(1));
}
