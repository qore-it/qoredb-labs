use super::feasible;
use qoredb_goals::TaskKey;
use qoredb_goals::envelope::{Job, Plan};

fn job(at: u64, ready: u64, by: u64, serial: u64, held: u64, hot: bool, after: u32) -> Job {
    Job {
        at_ns: at,
        ready_ns: ready,
        by_ns: by,
        serial_ns: serial,
        held_bytes: held,
        after_other: after,
        hot,
    }
}

fn plan(lanes: [Vec<Job>; 2], width: u32, frame: u64, hold: u64) -> Plan {
    Plan {
        schema: "qoredb-goals/envelope/v1".into(),
        task: TaskKey::new("toy", "prefix"),
        width,
        reserve_percent: 0,
        frame_ns: frame,
        probe_ns: 0,
        hold_bytes: hold,
        lanes,
    }
}

#[test]
fn solo_private_successor_overlaps_publication() {
    let p = plan(
        [
            vec![
                job(0, 0, 100, 20, 10, false, 0),
                job(0, 0, 50, 20, 10, false, 0),
            ],
            vec![],
        ],
        1,
        100,
        1000,
    );
    assert!(feasible(&p, "Solo", 10));
    assert!(!feasible(&p, "Stream", 10));
    assert!(!feasible(&p, "Fold", 10));
    assert!(!feasible(&p, "Solo", 11));
}

#[test]
fn stream_prepares_ready_heads_before_a_late_job() {
    let p = plan(
        [
            vec![
                job(0, 0, 108, 100, 10, false, 0),
                job(0, 50, 108, 1, 10, false, 0),
            ],
            vec![],
        ],
        2,
        1000,
        1000,
    );
    assert!(feasible(&p, "Stream", 5));
    assert!(!feasible(&p, "Fold", 5));
    assert!(!feasible(&p, "Cut", 5));
    assert!(feasible(&p, "Free", 5));
}

#[test]
fn cut_pays_a_step_per_hot_wave_fold_does_not() {
    let p = plan(
        [
            vec![
                job(0, 0, 25, 10, 10, true, 0),
                job(0, 0, 25, 10, 10, true, 0),
            ],
            vec![],
        ],
        2,
        100,
        1000,
    );
    assert!(!feasible(&p, "Cut", 5));
    assert!(feasible(&p, "Fold", 5));
    assert!(!feasible(&p, "Public", 5));
    assert!(feasible(&p, "Mixed", 5));
    assert!(feasible(&p, "Pipeline", 5));
    assert!(!feasible(&p, "Fold", 6));
}

#[test]
fn client_and_turn_add_the_reply_and_the_turn() {
    let p = plan(
        [
            vec![
                job(0, 0, 20000, 10, 10, true, 0),
                job(0, 0, 20000, 10, 10, true, 0),
            ],
            vec![],
        ],
        1,
        20000,
        1000,
    );
    assert!(feasible(&p, "Public", 0));
    assert!(feasible(&p, "Client", 0));
    assert!(!feasible(&p, "Turn", 0));
    assert!(feasible(&p, "Mixed", 0));
}

#[test]
fn mixed_gates_only_every_fourth_hot_ordinal() {
    let lane0: Vec<_> = (0..5)
        .map(|i| job(0, 0, if i == 4 { 20000 } else { 30000 }, 1, 10, true, 0))
        .collect();
    let p = plan([lane0, vec![]], 1, 30000, 1000);
    assert!(feasible(&p, "Public", 0));
    assert!(!feasible(&p, "Mixed", 0));
    assert!(!feasible(&p, "Client", 0));
}

#[test]
fn joint_input_requires_a_strictly_earlier_bulk_wave() {
    let with_joint = plan(
        [
            vec![job(0, 0, 27, 10, 10, false, 1)],
            vec![job(0, 0, 100, 10, 10, false, 0)],
        ],
        2,
        1000,
        1000,
    );
    let control = plan(
        [
            vec![job(0, 0, 27, 10, 10, false, 0)],
            vec![job(0, 0, 100, 10, 10, false, 0)],
        ],
        2,
        1000,
        1000,
    );
    assert!(!feasible(&with_joint, "Fold", 5));
    assert!(feasible(&control, "Fold", 5));
    assert!(!feasible(&with_joint, "Pipeline", 5));
    assert!(feasible(&control, "Pipeline", 5));
}

#[test]
fn pending_bytes_run_through_the_closing_wave() {
    let p = plan(
        [vec![job(0, 0, 1000, 1, 100, false, 0)], vec![]],
        1,
        1000,
        100,
    );
    assert!(feasible(&p, "Stream", 0));
    let mut tighter = p.clone();
    tighter.hold_bytes = 99;
    assert!(!feasible(&tighter, "Stream", 0));
}

#[test]
fn free_charges_no_worker_work_but_still_holds_offers() {
    let zero = plan([vec![job(0, 0, 100, 1, 100, false, 0)], vec![]], 1, 100, 1);
    assert!(feasible(&zero, "Free", 0));
    assert!(!feasible(&zero, "Stream", 0));
    let late = plan([vec![job(0, 5, 100, 1, 100, false, 0)], vec![]], 1, 100, 1);
    assert!(!feasible(&late, "Free", 0));
}

#[test]
fn zero_close_ignores_arrivals_at_the_same_instant() {
    let first = job(0, 1, 100, 1, 100, false, 0);
    let second = job(10, 10, 100, 1, 150, false, 0);
    let p = plan([vec![first, second], vec![]], 2, 100, 120);
    assert!(feasible(&p, "Free", 0));
    let mut tighter = p.clone();
    tighter.hold_bytes = 99;
    assert!(!feasible(&tighter, "Free", 0));
}

#[test]
fn free_still_respects_deadlines() {
    let p = plan([vec![job(0, 0, 0, 1, 1, false, 0)], vec![]], 1, 100, 10);
    assert!(feasible(&p, "Free", 0));
    assert!(!feasible(&p, "Stream", 0));
}

#[test]
fn width_one_costs_the_extra_publication() {
    let lanes = [
        vec![
            job(0, 0, 27, 10, 10, false, 0),
            job(0, 0, 27, 10, 10, false, 0),
        ],
        vec![],
    ];
    assert!(feasible(&plan(lanes.clone(), 2, 100, 1000), "Fold", 5));
    assert!(!feasible(&plan(lanes, 1, 100, 1000), "Fold", 5));
}

#[test]
fn free_worker_work_is_zero_but_the_step_is_not() {
    let p = plan(
        [
            vec![],
            vec![
                job(0, 0, 20, 1000, 10, false, 0),
                job(0, 10, 20, 1000, 10, false, 0),
                job(0, 20, 20, 1000, 10, false, 0),
            ],
        ],
        2,
        1000,
        1000,
    );
    assert!(feasible(&p, "Free", 0));
    assert!(!feasible(&p, "Fold", 0));
}

#[test]
fn worker_and_step_rounding_are_separate() {
    let p = plan([vec![job(0, 0, 4, 1, 10, false, 0)], vec![]], 1, 100, 10);
    let mut rounded = p.clone();
    rounded.reserve_percent = 20;
    assert!(feasible(&rounded, "Stream", 1));
    let mut tighter = rounded.clone();
    tighter.lanes[0][0].by_ns = 3;
    assert!(!feasible(&tighter, "Stream", 1));
}

#[test]
fn gated_modes_without_hot_work_match_pipeline() {
    let lanes = [
        vec![
            job(0, 0, 30, 10, 10, false, 0),
            job(0, 0, 30, 10, 10, false, 0),
        ],
        vec![],
    ];
    let p = plan(lanes, 2, 100, 1000);
    for mode in ["Pipeline", "Public", "Client", "Turn", "Mixed", "Fold"] {
        assert!(feasible(&p, mode, 5), "{mode}");
    }
    let mut tight = p.clone();
    for job in &mut tight.lanes[0] {
        job.by_ns = 24;
    }
    for mode in ["Pipeline", "Public", "Client", "Turn", "Mixed"] {
        assert!(!feasible(&tight, mode, 5), "{mode}");
    }
}

#[test]
fn solo_is_forced_to_one_position() {
    let p = plan(
        [
            vec![
                job(0, 0, 20, 10, 10, false, 0),
                job(0, 0, 20, 10, 10, false, 0),
            ],
            vec![],
        ],
        8,
        100,
        1000,
    );
    assert!(!feasible(&p, "Solo", 5));
    let mut tight = p.clone();
    for job in &mut tight.lanes[0] {
        job.by_ns = 38;
    }
    assert!(!feasible(&tight, "Solo", 15));
    assert!(feasible(&tight, "Pipeline", 15));
}

#[test]
#[should_panic(expected = "unknown prefix mode")]
fn mode_names_are_exact() {
    let p = plan([vec![job(0, 0, 10, 1, 1, false, 0)], vec![]], 1, 100, 10);
    let _ = feasible(&p, "solo", 0);
}
