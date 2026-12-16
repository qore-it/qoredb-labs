//! Auto mode: a miss is free, a hit pays one record and shares it.
use super::*;

#[test]
fn auto_mode_charges_nothing_on_a_miss_and_shares_a_cached_proof() {
    let payloads = versions();
    let seed = seeded(&payloads);
    let mut server = serve_with(
        &seed.db,
        &seed.objects,
        &seed.socket,
        FramePacking::Planned,
        Serve {
            rows: WIDTH,
            hot_rows: WIDTH as u64,
            reads: TierReadMode::Auto,
            shared: true,
        },
    );
    let mut c = server.client();
    hit_middle(&mut c, HITS);
    later(&mut c, 0);
    wait_through(&mut c, WIDTH as u64);
    wait_for(
        "external range",
        || c.tier().unwrap(),
        |s| s.info.through == WIDTH as u64 && !s.pending,
    );
    let status = zero(&mut c);
    assert!(matches!(status.mode, TierReadMode::Auto));
    assert_eq!(
        (status.head, status.through),
        (2 * WIDTH as u64, 0),
        "no durable proof prefix"
    );

    // The first lookup pays a verified whole object and learns a transient proof.
    let main = c.pin("main", None).unwrap();
    let before = Counts::of(&c.tier_proofs().unwrap());
    let reads = c.tier_reads().unwrap();
    assert_eq!(
        read(&mut c, &main, KEY, Selector::Exact(CHILD)),
        payloads[1]
    );
    assert_eq!(
        Counts::of(&c.tier_proofs().unwrap()),
        before,
        "a miss is no hit"
    );
    let after = c.tier_reads().unwrap();
    assert_eq!(after.whole_reads - reads.whole_reads, 1);
    assert_eq!(after.frame_reads, reads.frame_reads);
    assert_eq!(c.tier_cache().unwrap().misses, 1);

    // A hit pays one cached record and shares it with the anchor frame.
    let look = charge(&mut c, &main, CHILD);
    let p = look.proofs;
    let record = proof(WIDTH as u64);
    assert_eq!(p.cache, (1, record));
    assert_eq!(p.catalog, (0, 0));
    assert_eq!(p.reuses, (1, record));
    assert_eq!(p.frames.0, p.catalog.0 + p.cache.0 + p.reuses.0);
    assert_eq!((p.anchors.0, look.frames), (1, (2, p.frames.1)));
    assert_eq!((look.whole, look.objects), ((0, 0), 2));
    assert_eq!(c.tier_cache().unwrap().hits, 1);
    server.stop();
}
