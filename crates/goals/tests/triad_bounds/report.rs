use crate::model::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let next = a % b;
        a = b;
        b = next;
    }
    a
}

pub fn fraction(n: usize, d: usize) -> String {
    let divisor = gcd(n, d);
    let (n, d) = (n / divisor, d / divisor);
    if d == 1 {
        n.to_string()
    } else {
        format!("{n}/{d}")
    }
}

pub fn pairs(zones: &[usize]) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    for (a, &left) in zones.iter().enumerate() {
        for &right in &zones[a + 1..] {
            out.push(vec![left, right]);
        }
    }
    out
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LayoutCase {
    pub reads: usize,
    pub writes: usize,
    pub max_load: usize,
    pub ties: u64,
    pub vectors: Vec<Vec<usize>>,
}

pub fn layout_cases(zones: &ZonePackets, two_helpers: bool) -> Vec<LayoutCase> {
    let groups = vec![zones.clone()];
    let mut out = Vec::new();
    for (lost, failed) in zones.iter().enumerate() {
        let survivors: Vec<usize> = (0..4).filter(|&zone| zone != lost).collect();
        let helper_sets = if two_helpers {
            pairs(&survivors)
        } else {
            vec![survivors]
        };
        for helpers in helper_sets {
            let result = optimal_loads(&groups, lost, &helpers).expect("layout repair");
            out.push(LayoutCase {
                reads: result.reads,
                writes: failed.len(),
                max_load: result.max_load,
                ties: result.tie_choices,
                vectors: result.load_vectors,
            });
        }
    }
    out
}

pub fn uniform_case(cases: &[LayoutCase]) -> LayoutCase {
    let first = cases.first().expect("nonempty cases");
    for case in cases {
        assert_eq!(case, first, "layout cases must be uniform");
    }
    first.clone()
}

pub fn worst_single_data_reads(
    zones: &ZonePackets,
    data_packets: usize,
    survivor_count: usize,
) -> usize {
    let mut worst = 0usize;
    for zone_bits in 0usize..(1 << 4) {
        if zone_bits.count_ones() as usize != survivor_count {
            continue;
        }
        let helpers: Vec<usize> = (0..4)
            .filter(|&zone| zone_bits & (1 << zone) != 0)
            .collect();
        for data in 0..data_packets {
            let result = enumerate(zones, &helpers, &[1u8 << data]);
            worst = worst.max(result.min.expect("data packet readable"));
        }
    }
    worst
}

fn repair_json(case: &LayoutCase, original_units: usize) -> Value {
    json!({
        "reads_packets": case.reads,
        "reads_fraction": fraction(case.reads, original_units),
        "writes_packets": case.writes,
        "writes_fraction": fraction(case.writes, original_units),
        "optimal_max_helper_load_packets": case.max_load,
        "optimal_max_helper_load_fraction": fraction(case.max_load, original_units),
        "helper_load_vectors_sorted": case.vectors,
        "tie_choices": case.ties
    })
}

pub fn layout_report(
    name: &str,
    description: &str,
    original_units: usize,
    per_zone: Vec<usize>,
    all_three: &LayoutCase,
    two_helpers: &LayoutCase,
    worst: (usize, usize),
) -> Value {
    let stored: usize = per_zone.iter().sum();
    let (worst_three, worst_two) = worst;
    json!({
        "name": name,
        "description": description,
        "original_units": original_units,
        "packets_per_zone": per_zone,
        "stored_packets": stored,
        "stored_fraction": fraction(stored, original_units),
        "all_three_cases": 4,
        "repair_all_three": repair_json(all_three, original_units),
        "two_helper_cases": 12,
        "repair_two": repair_json(two_helpers, original_units),
        "worst_single_data_reads": {
            "three_survivors": {"packets": worst_three, "fraction": fraction(worst_three, original_units)},
            "two_survivors": {"packets": worst_two, "fraction": fraction(worst_two, original_units)}
        },
        "verified_by_enumeration": true
    })
}

pub fn lower_bound_report(groups: &[ZonePackets]) -> Value {
    let source_items = 12usize;
    let zone_totals: Vec<usize> = (0..4)
        .map(|zone| groups.iter().map(|group| group[zone].len()).sum())
        .collect();
    let stored: usize = zone_totals.iter().sum();
    assert_eq!(zone_totals, vec![7, 7, 7, 7]);
    assert_eq!(stored, 28);
    let mut direct_sites = Vec::new();
    for group in groups {
        for item in [1u8, 2, 4] {
            let sites: Vec<usize> = (0..4).filter(|&zone| group[zone].contains(&item)).collect();
            assert_eq!(sites.len(), 2);
            direct_sites.push(sites.len());
        }
    }
    assert_eq!(direct_sites.len(), source_items);
    assert!(direct_sites.iter().all(|&sites| sites >= 2));
    let pair_common_sum: usize = direct_sites
        .iter()
        .map(|&sites| sites * (sites - 1) / 2)
        .sum();
    assert_eq!(pair_common_sum, source_items);
    let mut min_slack = usize::MAX;
    let mut pairs_checked = 0usize;
    let mut common_sum = 0usize;
    for left in 0..4 {
        for right in left + 1..4 {
            let mut common = 0usize;
            for group in groups {
                for item in [1u8, 2, 4] {
                    if group[left].contains(&item) && group[right].contains(&item) {
                        common += 1;
                    }
                }
            }
            common_sum += common;
            let pair_storage = zone_totals[left] + zone_totals[right];
            let required = source_items + common;
            assert!(pair_storage >= required);
            min_slack = min_slack.min(pair_storage - required);
            pairs_checked += 1;
        }
    }
    assert_eq!(pairs_checked, 6);
    assert_eq!(common_sum, pair_common_sum);
    assert_eq!(min_slack, 0);
    assert_eq!(3 * stored, 6 * source_items + common_sum);
    assert_eq!(3 * stored, 7 * source_items);

    let mut examples = Vec::new();
    let mut minima = Vec::new();
    for units in [1usize, 2, 3, 12] {
        let minimum = (7 * units).div_ceil(3);
        let below = minimum - 1;
        assert!(3 * below < 7 * units && 7 * units <= 3 * minimum);
        minima.push(minimum);
        examples.push(json!({"S": units, "minimum": minimum, "adjacent_below": below}));
    }
    assert_eq!(minima, vec![3, 5, 7, 28]);
    assert!(3 * (stored - 1) < 7 * source_items);

    json!({
        "claim": "aggregate physical placement N >= 7/3 S",
        "proof": [
            "Pair {i,j}: n_i + n_j >= S + |D_i cap D_j|; common direct copies carry duplicate information while the pair must recover S.",
            "Sum over six pairs: 3N = sum_{i<j}(n_i+n_j) >= 6S + sum_{i<j}|D_i cap D_j|.",
            "One-zone direct availability gives each item k>=2 direct sites, so C(k,2)>=1 per item and the pair-common sum is >= S.",
            "Therefore 3N >= 7S and N >= 7S/3."
        ],
        "premises": [
            "Four independent cold failure zones.",
            "Each source item directly readable from one raw packet after any one zone failure.",
            "Any two surviving zones reconstruct all source items.",
            "No side channel, compression or helper mixing before transfer."
        ],
        "triad_equality": {
            "S": source_items,
            "N": stored,
            "fraction": fraction(stored, source_items),
            "packets_per_zone": zone_totals,
            "direct_sites_per_item": 2,
            "pair_common_sum": common_sum,
            "pair_storage_min_slack": min_slack,
            "pairs_checked": pairs_checked,
            "sum_check": "3*28 = 6*12 + 12 = 84 = 7*12"
        },
        "rational_boundary": {"fraction": "7/3", "floor": 2, "ceil": 3},
        "integer_boundary": {
            "S": 12,
            "minimum": 28,
            "adjacent_below": 27,
            "below_check": "3*27 = 81 < 84 = 7*12",
            "minimum_check": "3*28 = 84 = 7*12",
            "ceil_examples": examples
        },
        "caveats": [
            "Fixed placements; no claim over adaptive placement, migration or all codes.",
            "No side channel, compression, trusted metadata or helper pre-mixing.",
            "Requires four independent failure domains; shared-domain copies fail direct availability.",
            "Equal unit packets; ceiling 7S/3 is a necessary integer floor. Equality demonstrated on twelve units.",
            "Conditional on one-zone direct availability and any-pair reconstruction; not unconditional."
        ]
    })
}

pub fn negative_report(groups: &[ZonePackets]) -> Value {
    let group = &groups[0];
    assert!(!span_contains(&[1, 2], 7));
    let one_survivor = enumerate(group, &[1], &[1, 2, 4]);
    assert!(one_survivor.min.is_none());
    let empty = enumerate(group, &[], &[7]);
    assert!(empty.min.is_none());
    let basis = [truth_table_bit(0), truth_table_bit(1), truth_table_bit(2)];
    let parity_byte = packet_byte(7, &basis);
    let clean = packet_byte(1, &basis) ^ packet_byte(2, &basis) ^ packet_byte(4, &basis);
    assert_eq!(clean, parity_byte);
    let corrupted = packet_byte(2, &basis) ^ 1;
    let decoded = packet_byte(1, &basis) ^ corrupted ^ packet_byte(4, &basis);
    let corrupted_rows = (decoded ^ parity_byte).count_ones();
    assert_ne!(decoded, parity_byte);
    assert_eq!(corrupted_rows, 1);
    let mut possible_single = 0usize;
    for group in groups {
        for zone in 0..4 {
            if enumerate(group, &[zone], &[1, 2, 4]).min.is_some() {
                possible_single += 1;
            }
        }
    }
    assert_eq!(possible_single, 0);
    let copy_sites: Vec<usize> = (0..4).filter(|&zone| group[zone].contains(&1)).collect();
    assert_eq!(copy_sites, vec![2, 3]);
    let zone_domain = [0usize, 1, 0, 0];
    let independent_domains: BTreeSet<usize> =
        copy_sites.iter().map(|&zone| zone_domain[zone]).collect();
    assert_eq!(independent_domains.len(), 1);
    let survivors = [0usize, 1usize];
    let shared = enumerate(group, &survivors, &[1]);
    assert_eq!(shared.min, Some(3));
    let direct_remaining = survivors
        .iter()
        .filter(|&&zone| group[zone].contains(&1))
        .count();
    assert_eq!(direct_remaining, 0);
    json!({
        "missing": {
            "group": 0,
            "selected_masks_without_C": [1, 2],
            "parity_span_contains": false,
            "one_survivor_full_group_possible": false,
            "empty_helpers_parity_possible": false,
            "single_survivor_possible_cases": possible_single
        },
        "corruption": {
            "clean_parity": format!("0x{parity_byte:02x}"),
            "corrupted_rows": corrupted_rows,
            "decoded_differs": decoded != parity_byte
        },
        "shared_domain": {
            "item": "group0:A",
            "copy_sites": copy_sites,
            "naive_site_count": 2,
            "independent_domains": independent_domains.len(),
            "failed_domain": [2, 3],
            "survivors": survivors,
            "direct_copies_remaining": direct_remaining,
            "min_raw_reads_to_reconstruct_A": shared.min,
            "direct_available_after_domain_loss": false,
            "premise_two_independent_direct_domains": false
        }
    })
}
