//! A rebind that lost two coded groups keeps the charge and resets counters.
use super::*;

#[test]
fn a_rebind_with_two_groups_absent_resets_and_keeps_the_charge() {
    let payloads = versions();
    let dir = coded(&payloads);
    let root = dir.path();
    let mut server = serve_coded(
        root,
        FramePacking::Planned,
        false,
        TierReadMode::Frame,
        true,
    )
    .unwrap();
    let mut c = server.client();
    later(&mut c, 0);
    wait_through(&mut c, WIDTH as u64);
    wait_code(&mut c, WIDTH as u64);
    wait_proofs(&mut c, WIDTH as u64);
    let main = c.pin("main", None).unwrap();
    let healthy = dependent(&mut c, &main, WIDTH as u64);
    assert!(c.tier_proofs().unwrap().catalog_lookups > 0);
    server.stop();

    // Two of the four coded groups are offline. The surviving pair reads both
    // spans, and the new bind starts its counters at zero.
    hide_pair(root, 0, true);
    hide_pair(root, 1, true);
    let mut server = serve_coded(root, FramePacking::Off, true, TierReadMode::Frame, true).unwrap();
    let mut c = server.client();
    let code = c.tier_code().unwrap();
    assert_eq!((code.shards, code.available_mask), (4, 0b1111_0000));
    let status = zero(&mut c);
    assert_eq!(
        (status.head, status.through),
        (2 * WIDTH as u64, WIDTH as u64)
    );
    let cut = c.pin("main", None).unwrap();
    let objects = c.tier().unwrap().object_reads;
    let degraded = dependent(&mut c, &cut, WIDTH as u64);
    assert_eq!(degraded, healthy, "the same dependent child costs the same");
    assert_eq!(c.tier().unwrap().object_reads - objects, 2);
    let rebuilt = c.tier_code().unwrap();
    assert_eq!((rebuilt.verified_reads, rebuilt.shard_reads), (2, 4));
    assert_eq!(rebuilt.pair_checks, 2, "each span verifies one pair");
    assert!(
        rebuilt.missing <= 4,
        "only the two absent groups can be missed"
    );
    assert_eq!(rebuilt.invalid_lengths, 0);
    let charged = c.tier_proofs().unwrap().frame_bytes;
    assert!(
        rebuilt.read_bytes >= charged,
        "shards cover every charged span"
    );
    assert!(
        rebuilt.read_bytes <= charged + 4,
        "half-shard rounding is bounded"
    );
    assert_history(&mut c, &cut, KEY, &payloads);
    server.stop();
    hide_pair(root, 0, false);
    hide_pair(root, 1, false);
}
