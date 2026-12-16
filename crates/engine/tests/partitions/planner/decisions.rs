//! Size-only and demand-weighted placement on one real sealed range.
//!
//! Three near copies of one key let exactly one edge survive: the first link
//! saves the most bytes, the second protects a repeatedly read middle. Planned
//! must keep the first link even though that middle is read; adaptive must spend
//! a little of the saving to keep the middle independent and depend the unread
//! third version instead. A proven point read of a dependent frame fetches two
//! physical frames, so the decision is visible in real read charges.
use super::*;

/// Independent packed bytes of this exact seed, from a byte copy of its store.
fn independent_baseline(seed: &Seeded) -> u64 {
    let db = seed.dir.path().join("control-db");
    let objects = seed.dir.path().join("control-objects");
    let socket = seed.dir.path().join("control.sock");
    clone_store(&seed.db, &db);
    fs::create_dir(&objects).unwrap();
    let mut control = serve_plan(
        &db,
        &objects,
        &socket,
        FramePacking::Independent,
        WIDTH,
        WIDTH as u64,
        TierReadMode::Whole,
    );
    let mut c = control.client();
    later(&mut c, 0);
    wait_through(&mut c, WIDTH as u64);
    let status = c.packing().unwrap();
    assert_eq!(
        status.independent, WIDTH as u64,
        "every frame of the control is independently packed"
    );
    let plan = c.packing_plan().unwrap();
    assert_eq!(plan.mode, FramePacking::Independent);
    assert_plan_zero(&plan);
    control.stop();
    status.output_bytes
}

#[test]
fn planned_maximises_raw_saving_and_adaptive_protects_the_read_middle() {
    let payloads = versions();
    let seed = seeded(&payloads);
    let baseline = independent_baseline(&seed);

    // Planned: the largest raw saving wins even though the middle is read.
    let mut planned = sealed(&seed, FramePacking::Planned, TierReadMode::Frame);
    let info = planned.client.info().unwrap();
    let plan = planned.client.packing_plan().unwrap();
    let packing = planned.client.packing().unwrap();
    let compaction = planned.client.compaction().unwrap();
    assert_eq!(plan.store_id, info.store_id);
    assert!(matches!(plan.mode, FramePacking::Planned));
    assert_eq!((plan.head, plan.through), (2 * WIDTH as u64, WIDTH as u64));
    assert_eq!(
        (
            plan.capacity,
            plan.observations,
            plan.resident,
            plan.evicted
        ),
        (0, 0, 0, 0),
        "planned ignores demand entirely"
    );
    assert_eq!((plan.batches, plan.transactions), (1, WIDTH as u64));
    assert_eq!((plan.candidates, plan.selected), (2, 1));
    assert_eq!(plan.selected, packing.temporal);
    assert_eq!(
        (packing.independent, packing.temporal, packing.unchanged),
        (2, 1, 0)
    );
    assert_eq!((plan.candidate_reads, plan.selected_reads), (0, 0));
    assert_eq!((plan.read_cost_bytes, plan.penalty_units), (0, 0));
    assert!(plan.saved_bytes > 0);
    assert_eq!(plan.score_units, 8 * plan.saved_bytes);
    assert_eq!(plan.saved_bytes, plan.optimal_saved_bytes);
    assert_eq!(plan.saved_bytes, plan.greedy_saved_bytes);
    assert_eq!(
        plan.independent_bytes,
        plan.output_bytes + plan.saved_bytes,
        "the saved bytes are the baseline minus what was actually stored"
    );
    assert!(
        plan.independent_bytes < packing.input_bytes,
        "the baseline is the independent winner, not the compact winner"
    );
    assert_eq!(plan.output_bytes, packing.output_bytes);
    assert_eq!(plan.output_bytes, compaction.output_bytes);
    assert_eq!(
        plan.independent_bytes, baseline,
        "the plan's independent baseline is exactly the independent layout"
    );
    assert_eq!(
        frames_for(&mut planned.client, 2),
        2,
        "the read middle was made dependent"
    );
    assert_eq!(
        frames_for(&mut planned.client, 3),
        1,
        "the third version stays independent"
    );
    let cut = planned.client.pin("main", None).unwrap();
    assert_history(&mut planned.client, &cut, KEY, &payloads);
    planned.server.stop();
    drop(planned);

    // Adaptive: sixteen hits on the middle trade a little raw saving for one
    // fewer frame on every later read of it.
    let adaptive_seed = seeded(&payloads);
    let mut adaptive = sealed(&adaptive_seed, FramePacking::Adaptive, TierReadMode::Frame);
    let plan = adaptive.client.packing_plan().unwrap();
    let packing = adaptive.client.packing().unwrap();
    assert!(matches!(plan.mode, FramePacking::Adaptive));
    assert_eq!(plan.capacity, 4096);
    assert_eq!(
        (plan.observations, plan.resident),
        (HITS as u64, HITS as u64)
    );
    assert_eq!(plan.evicted, 0);
    assert_eq!((plan.batches, plan.transactions), (1, WIDTH as u64));
    assert_eq!((plan.candidates, plan.selected), (2, 1));
    assert_eq!(plan.selected, packing.temporal);
    assert_eq!(
        plan.candidate_reads, HITS as u64,
        "every recorded hit belongs to the candidate child"
    );
    assert_eq!(
        plan.selected_reads, 0,
        "the dependent child is the unread third version"
    );
    assert_eq!(
        (plan.read_cost_bytes, plan.penalty_units),
        (0, 0),
        "a plan that avoids the read child charges no read penalty"
    );
    assert_eq!(plan.score_units, 8 * plan.saved_bytes);
    assert!(plan.saved_bytes > 0);
    assert!(
        plan.saved_bytes < plan.greedy_saved_bytes,
        "demand must trade at least some raw saving"
    );
    assert_eq!(plan.greedy_saved_bytes, plan.optimal_saved_bytes);
    assert!(plan.optimal_saved_bytes > 0);
    assert!(
        plan.saved_bytes * 8 >= plan.optimal_saved_bytes * 7,
        "the demand-weighted plan keeps at least 7/8 of the best saving"
    );
    assert_eq!(plan.independent_bytes, plan.output_bytes + plan.saved_bytes);
    assert_eq!(plan.output_bytes, packing.output_bytes);
    assert_eq!(
        frames_for(&mut adaptive.client, 2),
        1,
        "the repeated middle stays independent"
    );
    assert_eq!(
        frames_for(&mut adaptive.client, 3),
        2,
        "the unread third version depends on the middle"
    );
    assert_eq!(
        counts(&mut adaptive.client).0,
        HITS as u64 + 2,
        "the two proven reads above are main point demand too"
    );
    let cut = adaptive.client.pin("main", None).unwrap();
    assert_history(&mut adaptive.client, &cut, KEY, &payloads);
    adaptive.server.stop();
    drop(adaptive);

    // The size-only control makes the same choice as planned, for comparison.
    let temporal_seed = seeded(&payloads);
    let mut temporal = sealed(&temporal_seed, FramePacking::Temporal, TierReadMode::Frame);
    assert_eq!(temporal.client.packing().unwrap().temporal, 1);
    assert_plan_zero(&temporal.client.packing_plan().unwrap());
    assert_eq!(
        frames_for(&mut temporal.client, 2),
        2,
        "size-only greedy also depends the read middle"
    );
    assert_eq!(frames_for(&mut temporal.client, 3), 1);
    temporal.server.stop();
}
