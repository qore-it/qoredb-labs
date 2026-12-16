//! Which reads become demand, and what a bind boundary resets.
//!
//! Adaptive packing may only use recent successful main-branch point reads.
//! Keys, payloads, misses, feeds, history, scans and other branches must not
//! reach the plan, a sealed position must stay demand, and a new bind starts
//! with an empty demand map without re-deciding any sealed range.
use super::*;

#[test]
fn adaptive_records_only_successful_main_point_reads() {
    let payloads = versions();
    let seed = seeded(&payloads);
    let mut server = seed.live(FramePacking::Adaptive, TierReadMode::Whole);
    let mut c = server.client();
    let main = c.pin("main", None).unwrap();
    let middle = VersionId {
        transaction: 2,
        ordinal: 0,
    };

    assert_eq!(counts(&mut c), (0, 0, 0), "a fresh bind records nothing");
    assert_eq!(c.packing_plan().unwrap().capacity, 4096);

    // A successful point read of any existing version is demand, not only Latest.
    for _ in 0..3 {
        let hit = point(&mut c, &main, KEY, Selector::Exact(middle)).expect("middle version");
        assert_eq!(hit.version.id, middle);
    }
    assert_eq!(counts(&mut c), (3, 3, 0));

    // Another branch is not main demand.
    c.fork("side", &main).unwrap();
    let side = c.pin("side", None).unwrap();
    point(&mut c, &side, KEY, Selector::Exact(middle)).expect("inherited middle");
    assert_eq!(counts(&mut c), (3, 3, 0));

    // A miss is not demand.
    assert!(point(&mut c, &main, "plan/missing", Selector::Latest).is_none());
    assert_eq!(counts(&mut c), (3, 3, 0));

    // Feeds, history and scans are not point demand.
    c.feed(&main, 0, PageLimits::default()).unwrap();
    c.history(&main, KEY, 0, PageLimits::default()).unwrap();
    c.search(
        &main,
        "plantoken",
        &SearchOptions {
            selector: SearchSelector::All,
            scan: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(counts(&mut c), (3, 3, 0));

    // Sealing uses the demand that was recorded before it prepared the range.
    later(&mut c, 0);
    wait_through(&mut c, WIDTH as u64);
    let plan = c.packing_plan().unwrap();
    assert_eq!(plan.observations, 3);
    assert_eq!(
        plan.candidate_reads, 3,
        "only recorded hits on the candidate child reach the plan"
    );
    assert_eq!(plan.transactions, WIDTH as u64);

    // A successfully read position stays demand after it seals.
    let sealed = VersionId {
        transaction: 1,
        ordinal: 0,
    };
    point(&mut c, &main, KEY, Selector::Exact(sealed)).expect("sealed base");
    assert_eq!(counts(&mut c), (4, 4, 0));
    assert_eq!(
        c.packing_plan().unwrap().candidate_reads,
        3,
        "a sealed decision never changes with later demand"
    );
    server.stop();
}

#[test]
fn adaptive_charges_demand_on_the_only_link_it_can_take() {
    let payloads = versions();
    let seed = seeded(&payloads[..2]);
    let mut server = serve_plan(
        &seed.db,
        &seed.objects,
        &seed.socket,
        FramePacking::Adaptive,
        2,
        2,
        TierReadMode::Frame,
    );
    let mut c = server.client();
    hit_middle(&mut c, HITS);
    // Two later writes push the only two positions out of the protected tail.
    for i in 0..2 {
        write(
            &mut c,
            &format!("charge{i}"),
            &format!("plan/charge/{i}"),
            &noise(500 + i as u64, 512),
            60 + i as i64,
        );
    }
    wait_through(&mut c, 2);
    wait_proofs(&mut c, 2);
    let plan = c.packing_plan().unwrap();
    assert_eq!(
        (plan.candidates, plan.selected),
        (1, 1),
        "one eligible link and no alternative placement"
    );
    assert_eq!(
        (plan.candidate_reads, plan.selected_reads),
        (HITS as u64, HITS as u64),
        "the only child carries every recorded hit"
    );
    assert!(
        plan.penalty_units > 0,
        "a plan that depends a read child must be charged"
    );
    assert!(plan.penalty_units <= plan.saved_bytes);
    assert!(plan.read_cost_bytes >= plan.penalty_units);
    assert_eq!(plan.score_units, 8 * plan.saved_bytes - plan.penalty_units);
    assert!(plan.score_units >= 7 * plan.saved_bytes);
    assert!(plan.score_units < 8 * plan.saved_bytes);
    assert_eq!(plan.saved_bytes, plan.optimal_saved_bytes);
    assert_eq!(plan.saved_bytes, plan.greedy_saved_bytes);
    assert_eq!(
        frames_for(&mut c, 2),
        2,
        "the only child had to become a reference"
    );
    let cut = c.pin("main", None).unwrap();
    assert_history(&mut c, &cut, KEY, &payloads[..2]);
    server.stop();
}

#[test]
fn adaptive_demand_window_holds_the_last_4096_positions() {
    let dir = temp();
    let db = dir.path().join("db");
    let objects = dir.path().join("objects");
    let socket = dir.path().join("db.sock");
    fs::create_dir(&objects).unwrap();
    const TOTAL: usize = 4097;
    {
        let mut store = Store::create(&db, StoreOptions::default()).unwrap();
        for i in 0..TOTAL {
            write_store(&mut store, &format!("plan/pos/{i}"), "x", i as i64 + 1);
        }
    }
    // One row per range and a protected tail: nothing seals during the reads.
    let mut server = serve_plan(
        &db,
        &objects,
        &socket,
        FramePacking::Adaptive,
        1,
        1_000_000,
        TierReadMode::Whole,
    );
    let mut c = server.client();
    let cut = c.pin("main", None).unwrap();
    for i in 0..TOTAL {
        let id = VersionId {
            transaction: i as u64 + 1,
            ordinal: 0,
        };
        let hit = point(&mut c, &cut, &format!("plan/pos/{i}"), Selector::Exact(id))
            .expect("recorded position");
        assert_eq!(hit.version.id, id);
    }
    let plan = c.packing_plan().unwrap();
    assert_eq!(plan.capacity, 4096);
    assert_eq!(plan.observations, TOTAL as u64);
    assert_eq!(plan.resident, 4096, "only the last 4096 hits stay resident");
    assert_eq!(plan.evicted, TOTAL as u64 - 4096);
    assert_eq!((plan.batches, plan.transactions), (0, 0));
    assert_eq!((plan.candidates, plan.selected), (0, 0));
    assert_eq!((plan.output_bytes, plan.saved_bytes), (0, 0));
    server.stop();
}

#[test]
fn plan_counters_reset_per_bind_and_keep_sealed_decisions() {
    let payloads = versions();
    let seed = seeded(&payloads);
    let mut live = sealed(&seed, FramePacking::Adaptive, TierReadMode::Frame);
    let before = live.client.packing_plan().unwrap();
    assert_eq!(before.observations, HITS as u64);
    assert_eq!((before.batches, before.selected), (1, 1));
    assert_eq!(
        frames_for(&mut live.client, 2),
        1,
        "the repeated middle is independent"
    );
    drop(live);

    let mut server = rebind(&seed, FramePacking::Adaptive, TierReadMode::Frame);
    let mut c = server.client();
    let plan = c.packing_plan().unwrap();
    assert!(matches!(plan.mode, FramePacking::Adaptive));
    assert_eq!((plan.head, plan.through), (2 * WIDTH as u64, WIDTH as u64));
    assert_eq!(plan.capacity, 4096);
    assert_eq!(
        (plan.observations, plan.resident, plan.evicted),
        (0, 0, 0),
        "demand is a per-bind window"
    );
    assert_eq!((plan.batches, plan.transactions), (0, 0));
    assert_eq!((plan.candidates, plan.selected), (0, 0));
    assert_eq!(
        (plan.independent_bytes, plan.output_bytes, plan.saved_bytes),
        (0, 0, 0)
    );
    assert_eq!((plan.greedy_saved_bytes, plan.optimal_saved_bytes), (0, 0));
    assert_eq!(
        (plan.read_cost_bytes, plan.penalty_units, plan.score_units),
        (0, 0, 0)
    );
    let status = c.packing().unwrap();
    assert!(status.packed_layout, "the packed layout is durable");
    assert_eq!(
        (status.head, status.through),
        (2 * WIDTH as u64, WIDTH as u64)
    );
    assert_eq!((status.batches, status.transactions), (0, 0));

    // The sealed decision is kept: the middle is independent, the third
    // version still depends on it and both still answer exactly.
    assert_eq!(frames_for(&mut c, 2), 1);
    assert_eq!(counts(&mut c).0, 1, "the new bind records fresh demand");
    assert_eq!(frames_for(&mut c, 3), 2);
    assert_eq!(counts(&mut c).0, 2);
    let cut = c.pin("main", None).unwrap();
    assert_history(&mut c, &cut, KEY, &payloads);
    assert_eq!(
        c.packing_plan().unwrap().selected,
        0,
        "a bind never re-plans sealed work"
    );
    server.stop();
}
