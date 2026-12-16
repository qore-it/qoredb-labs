//! Frame mode: one proof per lookup, controls for hot, whole and misses.
use super::*;

#[test]
fn frame_mode_shares_one_proof_with_a_dependent_point() {
    let payloads = versions();
    let seed = seeded(&payloads);
    let bound =
        || Store::open_bound(&seed.db, StoreOptions::default(), Some(&seed.objects)).unwrap();
    // Whole reads, and a store without a bound directory, cannot share proofs.
    assert!(bound().with_shared_proofs().is_err());
    let whole = bound().with_tier_reads(TierReadMode::Whole).unwrap();
    assert!(whole.with_shared_proofs().is_err());
    let bare = Store::create(seed.dir.path().join("bare"), StoreOptions::default()).unwrap();
    assert!(bare.with_shared_proofs().is_err());
    let framed = bound().with_tier_reads(TierReadMode::Frame).unwrap();
    let framed = framed.with_shared_proofs().unwrap();
    assert_eq!(framed.tier_read_mode(), TierReadMode::Frame);
    drop(framed);
    let cached = bound().with_tier_cache(188).unwrap();
    let cached = cached.with_shared_proofs().unwrap();
    assert_eq!(cached.tier_read_mode(), TierReadMode::Auto);
    drop(cached);

    let mut server = serve_with(
        &seed.db,
        &seed.objects,
        &seed.socket,
        FramePacking::Planned,
        Serve {
            rows: WIDTH,
            hot_rows: WIDTH as u64,
            reads: TierReadMode::Frame,
            shared: true,
        },
    );
    let mut c = server.client();
    let status = zero(&mut c);
    let info = c.info().unwrap();
    assert!(matches!(status.mode, TierReadMode::Frame));
    assert_eq!(
        (status.store_id, status.head, status.through),
        (info.store_id, WIDTH as u64, 0),
        "no sealed range is proven yet"
    );

    // Demand before the first range seals is a hot read: no proof is charged.
    hit_middle(&mut c, HITS);
    assert_eq!(Counts::of(&c.tier_proofs().unwrap()), Counts::default());
    later(&mut c, 0);
    wait_through(&mut c, WIDTH as u64);
    wait_proofs(&mut c, WIDTH as u64);
    let sealed = c.tier_proofs().unwrap();
    assert_eq!(
        (sealed.head, sealed.through),
        (2 * WIDTH as u64, WIDTH as u64)
    );
    assert_eq!(
        Counts::of(&sealed),
        Counts::default(),
        "sealing is no lookup"
    );
    let reads = c.tier_reads().unwrap();
    let record = proof(WIDTH as u64);
    assert_eq!(reads.info.ranges, 1);
    assert_eq!(
        reads.info.proof_bytes,
        record - 76,
        "the marker omits locators"
    );
    let main = c.pin("main", None).unwrap();
    let anchor = independent(&mut c, &main, WIDTH as u64);
    let child = dependent(&mut c, &main, WIDTH as u64);
    assert!(
        child < anchor,
        "a dependent frame is smaller than its anchor"
    );
    // A later request pays its own lookup; nothing survives between requests.
    assert_eq!(dependent(&mut c, &main, WIDTH as u64), child);
    // A hot point and a miss stay inside the catalog.
    let before = c.tier_proofs().unwrap();
    assert_eq!(
        read(&mut c, &main, "plan/later/0", Selector::Latest),
        noise(400, 512)
    );
    assert_eq!(Counts::of(&c.tier_proofs().unwrap()), Counts::of(&before));
    let before = c.tier_proofs().unwrap();
    assert!(point(&mut c, &main, "plan/missing", Selector::Latest).is_none());
    let missing = c.tier_proofs().unwrap();
    assert_eq!(
        Counts::of(&missing),
        Counts::of(&before),
        "a miss is no lookup"
    );

    // A later seal covers more history but never changes an earlier charge.
    for i in 0..WIDTH {
        let key = format!("plan/more/{i}");
        write(
            &mut c,
            &format!("more{i}"),
            &key,
            &noise(500 + i as u64, 512),
            60 + i as i64,
        );
    }
    wait_through(&mut c, 2 * WIDTH as u64);
    wait_proofs(&mut c, 2 * WIDTH as u64);
    let grown = c.tier_proofs().unwrap();
    assert_eq!(grown.through, 2 * WIDTH as u64);
    assert_eq!(c.tier_reads().unwrap().info.ranges, 2);
    let cut = c.pin("main", None).unwrap();
    assert_eq!(dependent(&mut c, &cut, WIDTH as u64), child);
    server.stop();

    // The whole-object control answers the same and leaves the counters at zero.
    let options = Serve {
        rows: WIDTH,
        hot_rows: 1_000_000,
        reads: TierReadMode::Whole,
        shared: false,
    };
    let mut whole = rebind_with(&seed, FramePacking::Planned, options);
    let mut w = whole.client();
    let status = w.tier_proofs().unwrap();
    assert!(matches!(status.mode, TierReadMode::Whole));
    assert!(!status.shared);
    let cut = w.pin("main", None).unwrap();
    assert_eq!(read(&mut w, &cut, KEY, Selector::Exact(CHILD)), payloads[1]);
    assert_eq!(Counts::of(&w.tier_proofs().unwrap()), Counts::default());
    assert_eq!(w.tier_reads().unwrap().frame_reads, 0);
    whole.stop();
}
