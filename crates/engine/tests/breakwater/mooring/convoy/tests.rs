use super::model;
use super::schedule::{median, p99, replay, strict_overlap};
use super::verdict::{self, ArmStats, ClassStats};
use qoredb::Conflict;

fn class(service: u64, median: u64, overlap: u64) -> ClassStats {
    ClassStats {
        blocks: 128,
        median_resolve_ns: median,
        overlap_blocks: overlap,
        overlap_pairs: overlap * 3,
        service_ns: service,
        cohort_service_ns: service.div_ceil(2),
        scheduled_p99_ns: 1_000,
        accepted_writes: 512,
        rejected_conflicts: 0,
        accepted_bytes: 1_000,
        timely_writes: 512,
        timely_bytes: 1_000,
    }
}

fn arm(index: usize, variant: &'static str, busy: bool, median: u64, service: u64) -> ArmStats {
    let independent = class(service, median, if variant == "Four" { 10 } else { 0 });
    ArmStats {
        index,
        variant,
        busy,
        overlap_blocks: independent.overlap_blocks,
        overlap_pairs: independent.overlap_pairs,
        median_resolve_ns: median,
        service_ns: service * 4,
        cohort_service_ns: service * 2,
        free_resolve_service_ns: service * 3,
        scheduled_p99_ns: 1_000,
        accepted_cohort_writes: 1_600,
        rejected_cohort_conflicts: 448,
        additional_writes: 512,
        read_only_decisions: 511,
        polls: 513,
        acks: 512,
        accepted_cohort_bytes: 1_000,
        additional_bytes: 1_000,
        changed_bytes: 2_000,
        timely_cohort_writes: 1_600,
        timely_cohort_bytes: 1_000,
        timely_additional_writes: 512,
        timely_additional_bytes: 1_000,
        timely_useful_writes: 2_112,
        timely_useful_bytes: 2_000,
        exact_peak_callers: 8,
        optimistic_peak_callers: 4,
        observed_max_callers: 8,
        exact_busy_excess_ns: 10,
        optimistic_busy_excess_ns: 0,
        evidence: true,
        operating_gate: true,
        classes: std::array::from_fn(|class_index| {
            if class_index == 0 {
                independent.clone()
            } else {
                class(service, median, 0)
            }
        }),
    }
}

#[test]
fn protocol_model_counts_and_shapes_are_exact() {
    let mut masks = [0u64; 3];
    let mut accepted = 0u64;
    let mut conflicts = 0u64;
    for block in 0..model::BLOCKS {
        let mask = model::expected_mask(block);
        match mask {
            1 => masks[0] += 1,
            5 => masks[1] += 1,
            15 => masks[2] += 1,
            other => panic!("unexpected mask {other}"),
        }
        let bits = mask.count_ones() as u64;
        accepted += bits;
        conflicts += 4 - bits;
    }
    assert_eq!(masks, [128, 32, 352]);
    assert_eq!((accepted, conflicts), (1_600, 448));
    let changes = model::expected_changes();
    assert_eq!(changes.len(), 2_112);
    assert_eq!(model::expected_changed_bytes(), 1_206_313);
    assert_eq!(
        model::changed_bytes_of(&changes),
        model::expected_changed_bytes()
    );
    assert_eq!(
        model::ordinary_bytes(7),
        changes[4]
            .events
            .iter()
            .map(|e| e.payload.len() as u64)
            .sum::<u64>()
    );
    let mut cohort = 0u64;
    let mut ordinary = 0u64;
    for change in &changes {
        if change.request_id.starts_with("convoy/") {
            cohort += change
                .events
                .iter()
                .map(|e| e.payload.len() as u64)
                .sum::<u64>();
        } else {
            ordinary += change
                .events
                .iter()
                .map(|e| e.payload.len() as u64)
                .sum::<u64>();
        }
    }
    assert_eq!(model::expected_changed_bytes(), cohort + ordinary);
}

#[test]
fn keys_and_conflict_reasons_match_the_frozen_protocol() {
    assert_eq!(
        model::keys(0, 0),
        ["site/0000/x/0/0/0", "site/0000/x/0/0/1"]
    );
    assert_eq!(
        model::keys(0, 1),
        ["site/1024/x/0/1/0", "site/1024/x/0/1/1"]
    );
    assert_eq!(
        model::keys(1, 1),
        ["site/0000/x/1/0/0", "site/1024/x/1/1/1"]
    );
    assert_eq!(
        model::keys(2, 0),
        ["site/0000/x/2/0/0", "site/1024/x/2/0/1"]
    );
    assert_eq!(
        model::keys(3, 3),
        ["site/0000/x/3/0/0", "site/0000/x/3/3/1"]
    );
    assert_eq!(model::conflict(1, 1), Some(Conflict::Write { index: 0 }));
    assert_eq!(
        model::conflict(1, 3),
        Some(Conflict::Condition { index: 1 })
    );
    assert_eq!(
        model::conflict(3, 1),
        Some(Conflict::Condition { index: 1 })
    );
    assert_eq!(
        model::conflict(3, 3),
        Some(Conflict::Condition { index: 1 })
    );
    assert_eq!(model::conflict(0, 1), None);
    assert_eq!(model::conflict(2, 0), None);
    assert!(model::accepted(1, 0) && !model::accepted(1, 1) && model::accepted(1, 2));
    assert!(model::accepted(3, 0) && !model::accepted(3, 1));
}

fn fixture(services: &[[u64; 4]]) -> Vec<[u64; 3]> {
    let mut groups = Vec::new();
    for (block, costs) in services.iter().enumerate() {
        for (offset, &cost) in model::STARTS.into_iter().zip(costs) {
            groups.push([block as u64 * 8 + offset, 0, cost]);
        }
    }
    groups
}

#[test]
fn earliest_replay_separates_real_and_free_resolution() {
    let groups = fixture(&[[20_000_000, 0, 0, 0], [0; 4]]);
    let exact = replay(&groups, &[8_000_000, 0], false);
    let free = replay(&groups, &[8_000_000, 0], true);
    assert_eq!(exact.peak_callers, 5);
    assert_eq!(free.peak_callers, 4);
    assert_eq!(exact.busy_excess_ns, 0);
    assert_eq!(free.busy_excess_ns, 0);

    let groups = fixture(&[[90_000_000, 0, 0, 0], [0; 4]]);
    let exact = replay(&groups, &[20_000_000, 0], false);
    let free = replay(&groups, &[20_000_000, 0], true);
    assert_eq!(exact.peak_callers, 9);
    // Form at 48 ms. Even without resolution the first reply is at
    // 118 ms: offer 8 is due at 112 ms and offer 9 at 128 ms.
    assert_eq!(free.peak_callers, 8);
    assert_eq!(exact.busy_excess_ns, 10_000_000);
    assert_eq!(free.busy_excess_ns, 0);
}

#[test]
fn overlap_median_and_tail_helpers_are_exact() {
    assert!(!strict_overlap([0, 10], [10, 20]));
    assert!(strict_overlap([0, 11], [10, 20]));
    assert!(!strict_overlap([0, 0], [0, 10]));
    assert_eq!(median(&mut []), 0);
    assert_eq!(median(&mut [1, 3]), 2);
    assert_eq!(median(&mut [4, 1, 2, 3]), 2);
    assert_eq!(median(&mut [3, 1, 2]), 2);
    let mut values: Vec<u64> = (1..=100).collect();
    assert_eq!(p99(&mut values), 99);
    assert_eq!(p99(&mut []), 0);
}

#[test]
fn pair_verdict_requires_worker_service_tail_useful_and_four_gates() {
    let one = arm(0, "One", false, 1_000, 100_000);
    let four = arm(1, "Four", false, 500, 90_000);
    let win = verdict::pair_verdict(0, &one, &four, true);
    assert_eq!(win["admitted"], true);
    assert_eq!(win["median_shorter"], true);
    assert_eq!(win["overlap_observed"], true);
    assert_eq!(win["service_10pct_less"], true);
    assert_eq!(win["scheduled_p99_not_worse"], true);
    assert_eq!(win["no_lost_useful"], true);
    assert_eq!(win["worker_condition"], true);
    assert_eq!(win["end_to_end_advantage"], true);
    assert_eq!(win["service_reduction_bps"], 1_000);
    let mut slow_cohort = four.clone();
    slow_cohort.classes[0].cohort_service_ns = one.classes[0].cohort_service_ns;
    assert_eq!(
        verdict::pair_verdict(0, &one, &slow_cohort, true)["service_10pct_less"],
        false
    );
    let mut slow_tail = four.clone();
    slow_tail.classes[0].scheduled_p99_ns += 1;
    assert_eq!(
        verdict::pair_verdict(0, &one, &slow_tail, true)["scheduled_p99_not_worse"],
        false
    );

    let same_median = verdict::pair_verdict(0, &one, &arm(1, "Four", false, 1_000, 90_000), true);
    assert_eq!(same_median["worker_condition"], false);
    assert_eq!(same_median["end_to_end_advantage"], false);

    let mut no_overlap = arm(1, "Four", false, 500, 90_000);
    no_overlap.overlap_blocks = 0;
    no_overlap.classes[0].overlap_blocks = 0;
    assert_eq!(
        verdict::pair_verdict(0, &one, &no_overlap, true)["overlap_observed"],
        false
    );

    let slightly_worse = verdict::pair_verdict(0, &one, &arm(1, "Four", false, 500, 90_001), true);
    assert_eq!(slightly_worse["service_10pct_less"], false);
    assert_eq!(slightly_worse["end_to_end_advantage"], false);

    let mut worse_tail = arm(1, "Four", false, 500, 90_000);
    worse_tail.scheduled_p99_ns = 1_001;
    assert_eq!(
        verdict::pair_verdict(0, &one, &worse_tail, true)["scheduled_p99_not_worse"],
        false
    );

    let mut lost = arm(1, "Four", false, 500, 90_000);
    lost.timely_useful_writes -= 1;
    assert_eq!(
        verdict::pair_verdict(0, &one, &lost, true)["no_lost_useful"],
        false
    );

    let no_four_gates = verdict::pair_verdict(0, &one, &four, false);
    assert_eq!(no_four_gates["worker_condition"], true);
    assert_eq!(no_four_gates["end_to_end_advantage"], false);

    let mut invalid = arm(0, "One", false, 1_000, 100_000);
    invalid.evidence = false;
    let rejected = verdict::pair_verdict(0, &invalid, &four, true);
    assert_eq!(rejected["admitted"], false);
    assert_eq!(rejected["worker_condition"], false);
    assert_eq!(rejected["end_to_end_advantage"], false);
}
