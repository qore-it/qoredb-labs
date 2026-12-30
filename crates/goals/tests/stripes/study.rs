//! Exhaustive partial-arrival mask study against the independent mask oracle.

use super::masks::{analyze_full, analyze_pair};
use super::model::{SITES, STRIPE_WIDTHS};
use super::oracle;
use serde_json::{Value, json};

pub fn set_bits(stripes: usize, pairs: &[(usize, usize)]) -> u32 {
    pairs.iter().fold(0u32, |bits, &(site, stripe)| {
        bits | (1 << (site * stripes + stripe))
    })
}

fn cyclic_bits(stripes: usize) -> u32 {
    let pairs = (0..SITES)
        .flat_map(|site| {
            let a = site % stripes;
            let b = (site + 1) % stripes;
            [(site, a), (site, b)]
        })
        .collect::<Vec<_>>();
    set_bits(stripes, &pairs)
}

pub fn masks() -> Value {
    let mut rows = Vec::new();
    let mut full_checks = 0u64;
    let mut pair_checks = 0u64;
    for stripes in STRIPE_WIDTHS {
        let total_bits = 1u32 << (SITES * stripes);
        let mut all_masks = 0u64;
        let mut short = 0u64;
        let mut considered = 0u64;
        let mut quorum = 0u64;
        let mut quorum_lt_two = 0u64;
        let mut quorum_zero = 0u64;
        let mut union_no_full = 0u64;
        let mut single_complete = 0u64;
        let mut pair_cases = 0u64;
        let mut pair_union_no_full = 0u64;
        let mut pair_survivor_quorum = 0u64;
        let mut pair_original_quorum_lt_two = 0u64;
        for bits_value in 0..total_bits {
            all_masks += 1;
            let full = analyze_full(bits_value, stripes);
            let expected = oracle::full(bits_value, stripes);
            assert_eq!(full, expected, "full mask mismatch {bits_value}");
            full_checks += 1;
            if full.nonempty < 3 {
                short += 1;
                continue;
            }
            considered += 1;
            if full.all_stripe_quorums {
                quorum += 1;
                if full.complete_voters < 2 {
                    quorum_lt_two += 1;
                }
                if full.complete_voters == 0 {
                    quorum_zero += 1;
                }
            }
            if full.union_without_full_site {
                union_no_full += 1;
            }
            if full.complete_voters == 1 {
                single_complete += 1;
            }
            for lost in 0..SITES {
                let pair = analyze_pair(bits_value, stripes, lost);
                let expected_pair = oracle::pair(bits_value, stripes, lost);
                assert_eq!(pair, expected_pair, "pair mismatch {bits_value}/{lost}");
                pair_checks += 1;
                pair_cases += 1;
                if expected_pair.union_without_full_site {
                    pair_union_no_full += 1;
                }
                if expected_pair.survivor_quorum {
                    pair_survivor_quorum += 1;
                }
                if expected_pair.original_all_quorum && expected_pair.complete_voters < 2 {
                    pair_original_quorum_lt_two += 1;
                }
            }
        }
        rows.push(json!({
            "stripes": stripes,
            "sites": SITES,
            "total_arrival_masks": all_masks,
            "under_three_nonempty": short,
            "considered_nonempty_at_least_three": considered,
            "all_stripe_quorums": quorum,
            "all_stripe_quorums_fewer_than_two_complete": quorum_lt_two,
            "all_stripe_quorums_zero_complete": quorum_zero,
            "fragment_union_without_full_site": union_no_full,
            "exactly_one_complete_site": single_complete,
            "pair_loss_cases": pair_cases,
            "pair_union_without_full_site": pair_union_no_full,
            "pair_both_complete": pair_survivor_quorum,
            "pair_original_quorum_fewer_than_two_complete": pair_original_quorum_lt_two
        }));
    }
    assert_eq!(cyclic_bits(3), 371);
    let three = analyze_full(371, 3);
    assert_eq!(three.complete_voters, 0);
    assert!(three.all_stripe_quorums);
    assert!(three.union_without_full_site);
    json!({
        "widths": rows,
        "oracle_full_checks": full_checks,
        "oracle_pair_checks": pair_checks,
        "cyclic_three": {
            "bits": 371,
            "analysis": three,
            "stripe_quorums_reconstruct_contents": true,
            "complete_voters": 0,
            "pair_union_recovery": "contents recoverable, no full voting site"
        }
    })
}
