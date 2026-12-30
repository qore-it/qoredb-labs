//! Independent finite storage-redundancy bounds over four cold failure zones.

#[path = "triad_bounds/model.rs"]
mod model;
#[path = "triad_bounds/report.rs"]
mod report;

use model::*;
use qoredb_goals::canonical::sha256_hex;
use report::*;
use serde_json::json;

#[test]
fn triad_bounds() {
    let groups = triad_groups();
    let basis = [truth_table_bit(0), truth_table_bit(1), truth_table_bit(2)];
    assert_eq!(basis, [0xaa, 0xcc, 0xf0]);
    let parity_byte = packet_byte(7, &basis);
    assert_eq!(parity_byte, 0x96);
    for row in 0u8..8 {
        let expected = (row & 1) ^ ((row >> 1) & 1) ^ ((row >> 2) & 1);
        assert_eq!((parity_byte >> row) & 1, expected);
    }

    let packets_per_zone: Vec<usize> = (0..4)
        .map(|zone| groups.iter().map(|group| group[zone].len()).sum())
        .collect();
    assert_eq!(packets_per_zone, vec![7, 7, 7, 7]);
    let stored_packets: usize = packets_per_zone.iter().sum();
    assert_eq!(stored_packets, 28);
    assert_eq!(stored_packets * 3, 7 * 12);

    let mut direct_three_cases = 0u32;
    let mut direct_three_max = 0usize;
    let mut direct_two_cases = 0u32;
    let mut direct_two_max = 0usize;
    let mut direct_two_one = 0u32;
    let mut direct_two_three = 0u32;
    let mut full_three_cases = 0u32;
    let mut full_three_min = usize::MAX;
    let mut full_three_max = 0usize;
    let mut full_two_cases = 0u32;
    let mut full_two_min = usize::MAX;
    let mut full_two_max = 0usize;
    for group in &groups {
        for zone_bits in 0usize..(1 << 4) {
            let survivor_count = zone_bits.count_ones() as usize;
            if survivor_count != 3 && survivor_count != 2 {
                continue;
            }
            let survivors: Vec<usize> = (0..4)
                .filter(|&zone| zone_bits & (1 << zone) != 0)
                .collect();
            let full = enumerate(group, &survivors, &[1, 2, 4]);
            let full_reads = full.min.expect("full group");
            if survivor_count == 3 {
                full_three_cases += 1;
                full_three_min = full_three_min.min(full_reads);
                full_three_max = full_three_max.max(full_reads);
            } else {
                full_two_cases += 1;
                full_two_min = full_two_min.min(full_reads);
                full_two_max = full_two_max.max(full_reads);
            }
            for target in [1u8, 2, 4] {
                let res = enumerate(group, &survivors, &[target]);
                let reads = res.min.expect("direct from survivors");
                if survivor_count == 3 {
                    assert_eq!(reads, 1);
                    direct_three_cases += 1;
                    direct_three_max = direct_three_max.max(reads);
                } else {
                    direct_two_cases += 1;
                    direct_two_max = direct_two_max.max(reads);
                    if reads == 1 {
                        direct_two_one += 1;
                    } else if reads == 3 {
                        direct_two_three += 1;
                    } else {
                        panic!("unexpected two-survivor read count {reads}");
                    }
                }
            }
        }
    }
    assert_eq!(direct_three_cases, 48);
    assert_eq!(direct_three_max, 1);
    assert_eq!(direct_two_cases, 72);
    assert_eq!(direct_two_max, 3);
    assert_eq!((direct_two_one, direct_two_three), (60, 12));
    assert_eq!(
        (full_three_min, full_three_max, full_three_cases),
        (3, 3, 16)
    );
    assert_eq!((full_two_min, full_two_max, full_two_cases), (3, 3, 24));

    let mut helper_states = 0u64;
    let mut subsets_checked = 0u64;
    let mut byte_checks = 0u64;
    for (parity_zone, group) in groups.iter().enumerate() {
        for lost in 0..4 {
            let survivors: Vec<usize> = (0..4).filter(|&zone| zone != lost).collect();
            let mut helper_sets = vec![survivors.clone()];
            helper_sets.extend(pairs(&survivors));
            for helpers in helper_sets {
                helper_states += 1;
                let targets = &group[lost];
                let res = enumerate(group, &helpers, targets);
                subsets_checked += res.checked;
                let expected = if lost == parity_zone {
                    3
                } else if helpers.len() == 3 {
                    2
                } else if helpers.contains(&parity_zone) {
                    3
                } else {
                    2
                };
                assert_eq!(
                    res.min,
                    Some(expected),
                    "parity={parity_zone} lost={lost} helpers={helpers:?}"
                );
                for selection in &res.minimal {
                    let masks: Vec<u8> = selection
                        .iter()
                        .map(|&(zone, index)| group[zone][index])
                        .collect();
                    for &target in targets {
                        assert_eq!(
                            reconstruct_byte(&masks, target, &basis),
                            Some(packet_byte(target, &basis))
                        );
                        byte_checks += 1;
                    }
                }
            }
        }
    }
    assert_eq!(helper_states, 64);
    assert_eq!(subsets_checked, 1216);
    assert!(byte_checks > 0);

    let mut all_three_cases = Vec::new();
    let mut two_helper_cases = Vec::new();
    for lost in 0..4 {
        let survivors: Vec<usize> = (0..4).filter(|&zone| zone != lost).collect();
        for (two, helpers) in std::iter::once((false, survivors.clone()))
            .chain(pairs(&survivors).into_iter().map(|pair| (true, pair)))
        {
            let result = optimal_loads(&groups, lost, &helpers).expect("rotation repair");
            let case = LayoutCase {
                reads: result.reads,
                writes: groups.iter().map(|group| group[lost].len()).sum(),
                max_load: result.max_load,
                ties: result.tie_choices,
                vectors: result.load_vectors,
            };
            if two {
                two_helper_cases.push(case);
            } else {
                all_three_cases.push(case);
            }
        }
    }
    assert_eq!(all_three_cases.len(), 4);
    assert_eq!(two_helper_cases.len(), 12);
    let triad_all = uniform_case(&all_three_cases);
    let triad_two = uniform_case(&two_helper_cases);
    assert_eq!(
        triad_all,
        LayoutCase {
            reads: 9,
            writes: 7,
            max_load: 3,
            ties: 2,
            vectors: vec![vec![3, 3, 3]],
        }
    );
    assert_eq!(
        triad_two,
        LayoutCase {
            reads: 11,
            writes: 7,
            max_load: 6,
            ties: 2,
            vectors: vec![vec![5, 6]],
        }
    );
    assert_eq!(triad_all.writes, 7);
    assert_eq!(triad_two.writes, 7);

    let edge = edge_layout();
    let edge_all_cases = layout_cases(&edge, false);
    let edge_two_cases = layout_cases(&edge, true);
    assert_eq!(edge_all_cases.len(), 4);
    assert_eq!(edge_two_cases.len(), 12);
    let edge_all = uniform_case(&edge_all_cases);
    let edge_two = uniform_case(&edge_two_cases);
    assert_eq!(
        edge_all,
        LayoutCase {
            reads: 3,
            writes: 3,
            max_load: 1,
            ties: 1,
            vectors: vec![vec![1, 1, 1]],
        }
    );
    assert_eq!(
        edge_two,
        LayoutCase {
            reads: 5,
            writes: 3,
            max_load: 3,
            ties: 2,
            vectors: vec![vec![2, 3]],
        }
    );
    assert_eq!(worst_single_data_reads(&edge, 5, 3), 1);
    assert_eq!(worst_single_data_reads(&edge, 5, 2), 5);

    let three = three_layout();
    let three_all_cases = layout_cases(&three, false);
    let three_two_cases = layout_cases(&three, true);
    assert_eq!(three_all_cases.len(), 4);
    assert_eq!(three_two_cases.len(), 12);
    let three_all = uniform_case(&three_all_cases);
    let three_two = uniform_case(&three_two_cases);
    assert_eq!(
        three_all,
        LayoutCase {
            reads: 3,
            writes: 3,
            max_load: 1,
            ties: 2,
            vectors: vec![vec![1, 1, 1]],
        }
    );
    assert_eq!(
        three_two,
        LayoutCase {
            reads: 3,
            writes: 3,
            max_load: 2,
            ties: 2,
            vectors: vec![vec![1, 2]],
        }
    );
    assert_eq!(worst_single_data_reads(&three, 4, 3), 1);
    assert_eq!(worst_single_data_reads(&three, 4, 2), 1);
    let edge_per_zone: Vec<usize> = edge.iter().map(Vec::len).collect();
    let three_per_zone: Vec<usize> = three.iter().map(Vec::len).collect();
    assert_eq!(edge_per_zone, vec![3, 3, 3, 3]);
    assert_eq!(three_per_zone, vec![3, 3, 3, 3]);
    let edge_stored: usize = edge_per_zone.iter().sum();
    let three_stored: usize = three_per_zone.iter().sum();
    assert_eq!((edge_stored, three_stored), (12, 12));

    let negatives = negative_report(&groups);
    let report = json!({
        "schema": "qoredb-goals/triad-bounds/v1",
        "protocol_sha256": sha256_hex(include_bytes!("../../../docs/research/triad-protocol.md")),
        "synthetic": true,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "hardware_timing": false,
        "model": {
            "zones": 4,
            "groups": 4,
            "source_items": 12,
            "stored_packets": 28,
            "packets_per_zone": packets_per_zone,
            "placement": "group p: P=A^B^C at zone p; pairs (B,C),(A,C),(A,B) at (p+1),(p+2),(p+3) mod 4",
            "unit": "one equal source item; original=12 units; parity is one unit; raw packets only"
        },
        "truth_table": {
            "independent_bits": 3,
            "rows": 8,
            "bytes": {"A": "0xaa", "B": "0xcc", "C": "0xf0", "parity": format!("0x{parity_byte:02x}")},
            "validated_all_rows": true
        },
        "direct_and_group": {
            "single_item_three_survivors": {"cases": direct_three_cases, "min": 1, "max": direct_three_max},
            "single_item_two_survivors": {"cases": direct_two_cases, "min": 1, "max": direct_two_max,
                "read_one_cases": direct_two_one, "read_three_cases": direct_two_three},
            "full_group_three_survivors": {"cases": full_three_cases, "min": full_three_min, "max": full_three_max},
            "full_group_two_survivors": {"cases": full_two_cases, "min": full_two_min, "max": full_two_max},
            "full_group_one_survivor_possible": false
        },
        "enumeration": {
            "helper_states": helper_states,
            "subsets_checked": subsets_checked,
            "minimal_witness_byte_checks": byte_checks,
            "scope": "every subset of surviving raw packets per small group; no helper mixing before transfer",
            "exact_minimal_queries_verified": true
        },
        "repair_rotations": {
            "rotations": 4,
            "all_three": {
                "cases": all_three_cases.len(),
                "reads_packets": triad_all.reads,
                "reads_fraction": fraction(triad_all.reads,12),
                "writes_packets": triad_all.writes,
                "writes_fraction": "7/12",
                "optimal_max_helper_load_packets": triad_all.max_load,
                "optimal_max_helper_load_fraction": fraction(triad_all.max_load, 12),
                "helper_load_vectors_sorted": triad_all.vectors,
                "tie_choices": triad_all.ties
            },
            "any_two": {
                "cases": two_helper_cases.len(),
                "reads_packets": triad_two.reads,
                "reads_fraction": fraction(triad_two.reads,12),
                "writes_packets": triad_two.writes,
                "writes_fraction": "7/12",
                "optimal_max_helper_load_packets": triad_two.max_load,
                "optimal_max_helper_load_fraction": fraction(triad_two.max_load, 12),
                "helper_load_vectors_sorted": triad_two.vectors,
                "tie_choices": triad_two.ties
            },
            "cross_check": {"reads_all_three": "9/12", "reads_two": "11/12", "writes": "7/12"}
        },
        "comparison": {
            "conditions": "repair one lost zone using all three or any two survivors; raw packet reads; writes restore the lost zone; shared packets count once per group",
            "triad": layout_report(
                "triad", "3 items per group; parity and three pairs; parity zone rotates over four groups",
                12, packets_per_zone, &triad_all, &triad_two, (direct_three_max, direct_two_max)
            ),
            "edge_d018": layout_report(
                "edge_d018", "5 data packets plus whole-group XOR parity on the six edges of K4, duplicated at endpoints",
                5, edge_per_zone, &edge_all, &edge_two,
                (worst_single_data_reads(&edge, 5, 3), worst_single_data_reads(&edge, 5, 2))
            ),
            "three_d018": layout_report(
                "three_d018", "4 quarters, 3 copies rotating the fourth omission",
                4, three_per_zone, &three_all, &three_two,
                (worst_single_data_reads(&three, 4, 3), worst_single_data_reads(&three, 4, 2))
            )
        },
        "lower_bound": lower_bound_report(&groups),
        "negatives": negatives,
        "limits": "Conditional finite combinatorial test, not cryptography, hardware timing, qualification, promotion or deployment."
    });
    let line = serde_json::to_string(&report).unwrap();
    println!("\nQOREDB_TRIAD_BOUNDS {line}");
}

#[test]
fn negative_controls_reject_missing_and_shared_domains() {
    let groups = triad_groups();
    let report = negative_report(&groups);
    assert_eq!(report["missing"]["parity_span_contains"], false);
    assert_eq!(report["missing"]["one_survivor_full_group_possible"], false);
    assert_eq!(report["missing"]["single_survivor_possible_cases"], 0);
    assert_eq!(report["corruption"]["decoded_differs"], true);
    assert_eq!(report["corruption"]["corrupted_rows"], 1);
    assert_eq!(
        report["shared_domain"]["direct_available_after_domain_loss"],
        false
    );
    assert_eq!(report["shared_domain"]["direct_copies_remaining"], 0);
    assert_eq!(report["shared_domain"]["independent_domains"], 1);
    assert_eq!(report["shared_domain"]["min_raw_reads_to_reconstruct_A"], 3);
    assert_eq!(
        report["shared_domain"]["premise_two_independent_direct_domains"],
        false
    );
}
