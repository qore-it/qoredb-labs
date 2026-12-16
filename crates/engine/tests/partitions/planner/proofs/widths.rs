//! An eight-row range cut short by the byte target charges its own width.
use super::*;

/// Sixteen positions whose eight-row range is cut short by the byte target.
fn irregular() -> (Vec<String>, Seeded) {
    let payloads = versions();
    let mut writes: Vec<(String, String)> = payloads
        .iter()
        .map(|payload| (KEY.to_owned(), payload.clone()))
        .collect();
    for i in 0..5 {
        writes.push((format!("plan/fill/{i}"), noise(330 + i as u64, LEN)));
    }
    for i in 8..16 {
        writes.push((format!("plan/tail/{i}"), noise(600 + i as u64, 512)));
    }
    (payloads, seeded_writes(&writes))
}

#[test]
fn an_irregular_range_charges_its_actual_proof_width() {
    let (payloads, seed) = irregular();
    let mut server = serve_with(
        &seed.db,
        &seed.objects,
        &seed.socket,
        FramePacking::Planned,
        Serve {
            rows: 8,
            hot_rows: 2,
            reads: TierReadMode::Frame,
            shared: true,
        },
    );
    let mut c = server.client();
    wait_through(&mut c, 7);
    wait_proofs(&mut c, 7);
    let reads = c.tier_reads().unwrap();
    assert_eq!(
        (reads.info.external_through, reads.info.external_ranges),
        (7, 1)
    );
    let width = reads.info.external_through;
    assert_eq!(width, 7, "eight rows of this size exceed the 64 KiB target");
    assert_eq!(reads.info.proof_bytes, 40 + 36 * width);
    assert_eq!(reads.info.ranges, 1);
    let status = zero(&mut c);
    assert_eq!((status.head, status.through), (16, 7), "nine rows stay hot");
    assert_eq!(c.packing().unwrap().temporal, 1);

    // The short range's own width, not the configured eight, sets the charge.
    let main = c.pin("main", None).unwrap();
    let anchor = independent(&mut c, &main, width);
    let child = dependent(&mut c, &main, width);
    assert!(child < anchor);
    let p = Counts::of(&c.tier_proofs().unwrap());
    assert_eq!(p.catalog, (2, 2 * proof(width)));
    assert_eq!(p.reuses, (1, proof(width)));
    assert_eq!((p.anchors.0, p.frames.0), (1, 3));
    assert_eq!(c.tier_reads().unwrap().frame_reads, 3);

    let cut = c.pin("main", None).unwrap();
    assert_history(&mut c, &cut, KEY, &payloads);
    assert_eq!(
        read(&mut c, &cut, "plan/fill/0", Selector::Latest),
        noise(330, LEN)
    );
    server.stop();
}
