//! Auto mode: only successful transient proof hits are counted, and one
//! resident record still serves both frames of the paired reference.

use super::*;

#[test]
fn auto_mode_counts_only_successful_transient_proof_hits() {
    let temp = workspace();
    let pair = seed_pair(&temp);

    let socket = temp.path().join("shared.sock");
    let mut server = Server::start(
        &ServeSpec::new(&pair.root, &socket)
            .tier(&pair.directory, None, true)
            .tier_read("auto")
            .share_proofs(),
    );
    assert_eq!(
        server.ready["share_proofs"],
        json!(true),
        "{}",
        server.ready
    );
    assert_eq!(
        server.ready["tier_cache_bytes"],
        json!(DEFAULT_CACHE),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).unwrap();
    let start = tier_proofs(&mut client);
    assert_report(&start, "auto", true);
    assert_eq!(start["head"], json!(HEAD), "{start}");
    assert_eq!(start["through"], json!(0), "no durable index: {start}");
    assert_zero(&start);

    // A cold point is a whole-range miss: it learns, but no successful hit.
    point_exact(&mut client, 2, &pair.middle);
    let cold = delta(&start, &tier_proofs(&mut client));
    assert_zero(&cold);

    let warm_before = tier_proofs(&mut client);
    point_exact(&mut client, 2, &pair.middle);
    let warm = delta(&warm_before, &tier_proofs(&mut client));
    assert_frame_sum(&warm);
    assert_eq!(count(&warm, "frame_reads"), 2, "{warm}");
    assert_eq!(count(&warm, "cache_lookups"), 1, "{warm}");
    assert_eq!(count(&warm, "cache_bytes"), PROOF_LEN, "{warm}");
    assert_eq!(count(&warm, "catalog_lookups"), 0, "{warm}");
    assert_eq!(count(&warm, "catalog_bytes"), 0, "{warm}");
    assert_eq!(count(&warm, "reuses"), 1, "{warm}");
    assert_eq!(count(&warm, "reused_bytes"), PROOF_LEN, "{warm}");
    assert_eq!(count(&warm, "anchor_reads"), 1, "{warm}");
    assert!(count(&warm, "anchor_bytes") > 0, "{warm}");
    assert_state(&tier_proofs(&mut client), true);

    let repeat_before = tier_proofs(&mut client);
    point_exact(&mut client, 2, &pair.middle);
    let repeat = delta(&repeat_before, &tier_proofs(&mut client));
    assert_eq!(repeat, warm, "the resident record is still one visit");

    let cache = client.ok(json!({"op": "tier_cache"}));
    assert_eq!(cache["mode"], json!("auto"), "{cache}");
    assert_eq!(cache["budget_bytes"], json!(DEFAULT_CACHE), "{cache}");
    assert!(
        cache["hits"].as_u64().unwrap_or(0) >= 1,
        "the untouched cache report still sees hits: {cache}"
    );
    stop(&mut server, &mut client);

    // The control keeps two successful transient hits for the same pair.
    let socket = temp.path().join("plain.sock");
    let mut server = Server::start(
        &ServeSpec::new(&pair.root, &socket)
            .tier(&pair.directory, None, true)
            .tier_read("auto"),
    );
    assert_eq!(
        server.ready["share_proofs"],
        json!(false),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).unwrap();
    let plain = tier_proofs(&mut client);
    assert_report(&plain, "auto", false);
    assert_zero(&plain);
    point_exact(&mut client, 2, &pair.middle);
    let plain_cold = delta(&plain, &tier_proofs(&mut client));
    assert_zero(&plain_cold);
    let plain_before = tier_proofs(&mut client);
    point_exact(&mut client, 2, &pair.middle);
    let plain_warm = delta(&plain_before, &tier_proofs(&mut client));
    assert_frame_sum(&plain_warm);
    assert_eq!(count(&plain_warm, "frame_reads"), 2, "{plain_warm}");
    assert_eq!(count(&plain_warm, "cache_lookups"), 2, "{plain_warm}");
    assert_eq!(
        count(&plain_warm, "cache_bytes"),
        2 * PROOF_LEN,
        "{plain_warm}"
    );
    assert_eq!(count(&plain_warm, "reuses"), 0, "{plain_warm}");
    assert_eq!(count(&plain_warm, "reused_bytes"), 0, "{plain_warm}");
    assert_eq!(count(&plain_warm, "anchor_reads"), 1, "{plain_warm}");
    assert_eq!(
        count(&plain_warm, "frame_bytes"),
        count(&warm, "frame_bytes"),
        "sharing saves one transient record hit, not a frame"
    );
    assert_state(&tier_proofs(&mut client), false);
    stop(&mut server, &mut client);
}
