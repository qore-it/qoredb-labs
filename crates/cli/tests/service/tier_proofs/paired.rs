//! Frame mode: one durable catalog record serves a referenced child and its
//! verified anchor, against the whole-read and two-record controls.

use super::*;

#[test]
fn frame_mode_shares_one_catalog_record_for_a_paired_temporal_point() {
    let temp = workspace();
    let pair = seed_pair(&temp);

    // Whole reads are the control: they verify the full range and stay outside
    // the sparse proof counters.
    let socket = temp.path().join("whole.sock");
    let mut server =
        Server::start(&ServeSpec::new(&pair.root, &socket).tier(&pair.directory, None, true));
    assert_eq!(
        server.ready["share_proofs"],
        json!(false),
        "{}",
        server.ready
    );
    assert_eq!(
        server.ready["tier_read"],
        json!("whole"),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).unwrap();
    let control = tier_proofs(&mut client);
    assert_report(&control, "whole", false);
    assert_eq!(control["head"], json!(HEAD), "{control}");
    assert_eq!(control["through"], json!(0), "{control}");
    assert_zero(&control);
    point_exact(&mut client, 2, &pair.middle);
    point_exact(&mut client, 1, &pair.first);
    assert_eq!(
        tier_proofs(&mut client),
        control,
        "whole reads must not enter the proof counters"
    );
    stop(&mut server, &mut client);

    let socket = temp.path().join("shared.sock");
    let mut server = Server::start(
        &ServeSpec::new(&pair.root, &socket)
            .tier(&pair.directory, Some(5), false)
            .tier_read("frame")
            .share_proofs(),
    );
    assert_eq!(
        server.ready["share_proofs"],
        json!(true),
        "{}",
        server.ready
    );
    assert_eq!(
        server.ready["tier_read"],
        json!("frame"),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).unwrap();
    let proven = wait_for(&mut client, json!({"op": "tier_reads"}), |state| {
        state["pending"] == json!(false)
            && state["through"] == SEALED
            && state["external_through"] == SEALED
    });
    assert_eq!(proven["mode"], json!("frame"), "{proven}");
    let start = tier_proofs(&mut client);
    assert_report(&start, "frame", true);
    assert_eq!(start["head"], json!(HEAD), "{start}");
    assert_eq!(start["through"], json!(SEALED), "{start}");
    assert_zero(&start);

    // The history page replays every version from whole verified objects.
    let cut = client.ok(json!({"op": "pin", "branch": "main"}));
    let history = client.ok(json!({"op": "history", "cut": cut, "entity": "doc", "after": 0}));
    let rows = history["items"].as_array().expect("history items");
    assert_eq!(
        rows.len(),
        3,
        "both paired versions and the tail: {history}"
    );
    assert_eq!(
        rows[0]["operation"]["payload"],
        json!(pair.first),
        "{history}"
    );
    assert_eq!(
        rows[1]["operation"]["payload"],
        json!(pair.middle),
        "{history}"
    );
    assert_eq!(
        rows[2]["operation"]["payload"],
        json!(pair.latest),
        "{history}"
    );
    assert_eq!(
        tier_proofs(&mut client),
        start,
        "history stays on whole verified objects"
    );

    // The independent anchor costs one record and one proven frame.
    let anchor_before = tier_proofs(&mut client);
    point_exact(&mut client, 1, &pair.first);
    let anchor = delta(&anchor_before, &tier_proofs(&mut client));
    assert_frame_sum(&anchor);
    assert_eq!(count(&anchor, "frame_reads"), 1, "{anchor}");
    assert_eq!(count(&anchor, "catalog_lookups"), 1, "{anchor}");
    assert_eq!(count(&anchor, "catalog_bytes"), PROOF_LEN, "{anchor}");
    assert_eq!(count(&anchor, "cache_lookups"), 0, "{anchor}");
    assert_eq!(count(&anchor, "reuses"), 0, "{anchor}");
    assert_eq!(count(&anchor, "reused_bytes"), 0, "{anchor}");
    assert_eq!(count(&anchor, "anchor_reads"), 0, "{anchor}");
    assert_eq!(count(&anchor, "anchor_bytes"), 0, "{anchor}");
    let anchor_len = count(&anchor, "frame_bytes");
    assert!(anchor_len > 0, "{anchor}");

    // One record serves the referenced child and its verified anchor: two
    // proven frames, one catalog visit, one reuse.
    let child_before = tier_proofs(&mut client);
    point_exact(&mut client, 2, &pair.middle);
    let child = delta(&child_before, &tier_proofs(&mut client));
    assert_frame_sum(&child);
    assert_eq!(count(&child, "frame_reads"), 2, "{child}");
    assert_eq!(count(&child, "catalog_lookups"), 1, "{child}");
    assert_eq!(count(&child, "catalog_bytes"), PROOF_LEN, "{child}");
    assert_eq!(count(&child, "cache_lookups"), 0, "{child}");
    assert_eq!(count(&child, "cache_bytes"), 0, "{child}");
    assert_eq!(count(&child, "reuses"), 1, "{child}");
    assert_eq!(count(&child, "reused_bytes"), PROOF_LEN, "{child}");
    assert_eq!(count(&child, "anchor_reads"), 1, "{child}");
    assert_eq!(count(&child, "anchor_bytes"), anchor_len, "{child}");
    assert!(
        count(&child, "frame_bytes") > anchor_len,
        "the child frame is charged after its anchor: {child}"
    );
    assert_state(&tier_proofs(&mut client), true);

    // Repeating the same point charges the same one-record lookup.
    let repeat_before = tier_proofs(&mut client);
    point_exact(&mut client, 2, &pair.middle);
    let repeat = delta(&repeat_before, &tier_proofs(&mut client));
    assert_eq!(repeat, child, "a repeat is not served from a proof cache");

    let reads = tier_reads(&mut client);
    assert_eq!(reads["mode"], json!("frame"), "{reads}");
    assert!(
        count(&reads, "frame_reads") >= 3,
        "the sparse reads are still reported by tier_reads: {reads}"
    );
    assert!(
        count(&reads, "whole_reads") > 0,
        "history stayed whole: {reads}"
    );
    stop(&mut server, &mut client);

    // The unchanged control: the same store without sharing visits two records
    // for the same paired frames.
    let socket = temp.path().join("plain.sock");
    let mut server = Server::start(
        &ServeSpec::new(&pair.root, &socket)
            .tier(&pair.directory, None, true)
            .tier_read("frame"),
    );
    assert_eq!(
        server.ready["share_proofs"],
        json!(false),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).unwrap();
    let plain = tier_proofs(&mut client);
    assert_report(&plain, "frame", false);
    assert_eq!(plain["through"], json!(SEALED), "{plain}");
    assert_zero(&plain);
    let plain_anchor_before = tier_proofs(&mut client);
    point_exact(&mut client, 1, &pair.first);
    let plain_anchor = delta(&plain_anchor_before, &tier_proofs(&mut client));
    assert_eq!(
        count(&plain_anchor, "frame_bytes"),
        anchor_len,
        "{plain_anchor}"
    );
    let plain_child_before = tier_proofs(&mut client);
    point_exact(&mut client, 2, &pair.middle);
    let plain_child = delta(&plain_child_before, &tier_proofs(&mut client));
    assert_frame_sum(&plain_child);
    assert_eq!(count(&plain_child, "frame_reads"), 2, "{plain_child}");
    assert_eq!(count(&plain_child, "catalog_lookups"), 2, "{plain_child}");
    assert_eq!(
        count(&plain_child, "catalog_bytes"),
        2 * PROOF_LEN,
        "{plain_child}"
    );
    assert_eq!(count(&plain_child, "reuses"), 0, "{plain_child}");
    assert_eq!(count(&plain_child, "reused_bytes"), 0, "{plain_child}");
    assert_eq!(count(&plain_child, "anchor_reads"), 1, "{plain_child}");
    assert_eq!(
        count(&plain_child, "anchor_bytes"),
        anchor_len,
        "{plain_child}"
    );
    assert_eq!(
        count(&plain_child, "frame_bytes"),
        count(&child, "frame_bytes"),
        "sharing saves a record visit, not a frame"
    );
    assert_state(&tier_proofs(&mut client), false);
    stop(&mut server, &mut client);
}
