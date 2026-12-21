//! Independent exhaustive validation of the D076 choice synthesis surface.

use std::collections::BTreeSet;

#[path = "choice/exhaustive.rs"]
mod exhaustive;
#[path = "choice/generic.rs"]
mod generic;
#[path = "choice/oracle.rs"]
mod oracle;

fn normalize(raw: [u8; 4]) -> [u8; 4] {
    let mut map = [u8::MAX; 4];
    let mut next = 0u8;
    let mut out = [0u8; 4];
    for (position, value) in raw.into_iter().enumerate() {
        let slot = &mut map[value as usize];
        if *slot == u8::MAX {
            *slot = next;
            next += 1;
        }
        out[position] = *slot;
    }
    out
}

#[test]
fn canonical_partitions_cover_all_four_state_partitions() {
    let partitions = oracle::canonical_partitions();
    assert_eq!(partitions.len(), 15);
    assert_eq!(partitions[0], [0, 0, 0, 0]);
    let unique: BTreeSet<[u8; 4]> = partitions.iter().copied().collect();
    assert_eq!(unique.len(), 15);
    for partition in &partitions {
        assert!(oracle::is_canonical(*partition));
        assert_eq!(normalize(*partition), *partition);
    }
    for code in 0..256usize {
        let raw = [
            (code & 3) as u8,
            ((code >> 2) & 3) as u8,
            ((code >> 4) & 3) as u8,
            ((code >> 6) & 3) as u8,
        ];
        assert!(unique.contains(&normalize(raw)));
    }
}

#[test]
fn exhaustive_layout_mask_loss_voter_grid() {
    let summary = exhaustive::run();
    assert_eq!(summary.layouts, 3375);
    assert_eq!(summary.configs, 81_000);
    assert_eq!(summary.channels, 243_000);
    assert_eq!(summary.distinguish_cross_checks, 243_000);
    assert_eq!(summary.alphabet_dist[2], [0, 0, 0, 0, 81_000]);
    assert!(summary.decode_checks > 0);
    assert!(summary.decode_refusals_expected > 0);
    assert!(summary.empty_fragment_successes > 0);
    assert!(summary.partial_fragment_successes > 0);
    assert!(summary.unconfirmed_rejections > 0);
    assert!(summary.impossible_symbol_rejections > 0);
    assert!(summary.monotonic_checks > 0);
    assert!((1..=64).contains(&summary.distinct_patterns));
    println!("exhaustive summary {summary:?}");
}

#[test]
fn generic_distinguish_validation_and_odd_cycles() {
    generic::distinguish_validation_and_generic();
}

#[test]
fn joint_order_lower_bounds_across_distinct_patterns() {
    generic::joint_order_lower_bounds();
}

#[test]
fn correlated_unavailability_impossible_inputs_and_refusals() {
    generic::targeted_correlations_and_refusals();
}
