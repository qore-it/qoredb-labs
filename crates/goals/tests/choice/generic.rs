use std::collections::{BTreeSet, HashMap};

use qoredb_goals::tournament::choice::{Loss, distinguish, synthesize};

use super::oracle;

fn rows_for_graph(num: usize, edges: u64) -> Vec<Vec<u8>> {
    let pairs = num * (num - 1) / 2;
    let edges = edges & ((1u64 << pairs) - 1);
    let mut rows = Vec::new();
    for i in 1..num {
        for j in 0..i {
            if edges & (1u64 << oracle::pair_index(i, j)) == 0 {
                continue;
            }
            let mut next = 1u8;
            let mut row = vec![0u8; num];
            for (vertex, cell) in row.iter_mut().enumerate() {
                if vertex != i && vertex != j {
                    *cell = next;
                    next += 1;
                }
            }
            rows.push(row);
        }
    }
    if rows.is_empty() {
        rows.push((0..num as u8).collect());
    }
    assert!(rows.len() <= 64);
    rows
}

fn complete_edges(num: usize) -> u64 {
    (1u64 << (num * (num - 1) / 2)) - 1
}

fn cycle_edges(num: usize) -> u64 {
    assert!(num >= 3);
    let mut edges = 0u64;
    for i in 0..num {
        let j = (i + 1) % num;
        let (high, low) = if i > j { (i, j) } else { (j, i) };
        edges |= 1u64 << oracle::pair_index(high, low);
    }
    edges
}

fn check_distinguish_case(
    target: &[u8],
    observations: &[Vec<u8>],
    cache: &mut oracle::ChromaticCache,
) -> usize {
    let num = target.len();
    let edges = oracle::induced_edges(target, observations);
    let labels = distinguish(target, observations).unwrap_or_else(|error| {
        panic!("distinguish failed target={target:?} rows={observations:?}: {error}")
    });
    assert_eq!(labels.len(), num);
    assert!(
        oracle::canonical_labels(&labels),
        "noncanonical labels target={target:?} rows={observations:?} labels={labels:?}"
    );
    let least = oracle::chromatic(num, edges, cache);
    assert_eq!(
        oracle::label_alphabet(&labels),
        least,
        "alphabet target={target:?} rows={observations:?} edges={edges:x} labels={labels:?}"
    );
    for row in observations {
        assert_eq!(row.len(), num);
        for i in 1..num {
            for j in 0..i {
                if row[i] == row[j] && target[i] != target[j] {
                    assert_ne!(
                        labels[i], labels[j],
                        "observation plus label failed target={target:?} row={row:?} labels={labels:?}"
                    );
                }
            }
        }
    }
    for i in 1..num {
        for j in 0..i {
            if edges & (1u64 << oracle::pair_index(i, j)) != 0 {
                assert_ne!(labels[i], labels[j]);
            }
        }
    }
    least
}

fn check_graph(num: usize, edges: u64, cache: &mut oracle::ChromaticCache) -> usize {
    let target: Vec<u8> = (0..num as u8).collect();
    let observations = rows_for_graph(num, edges);
    let least = check_distinguish_case(&target, &observations, cache);
    assert_eq!(least, oracle::chromatic(num, edges, cache));
    least
}

pub fn distinguish_validation_and_generic() {
    assert!(distinguish(&[], &[vec![]]).is_err());
    assert!(distinguish(&[0u8; 9], &[vec![0u8; 9]]).is_err());
    assert!(distinguish(&[0], &[]).is_err());
    let too_many: Vec<Vec<u8>> = (0..65).map(|_| vec![0u8]).collect();
    assert!(distinguish(&[0], &too_many).is_err());
    assert!(distinguish(&[0, 1], &[vec![0]]).is_err());
    assert!(distinguish(&[0, 1], &[vec![0, 1], vec![0, 1, 2]]).is_err());

    let one_labels = distinguish(&[0], &vec![vec![0u8]; 64]).expect("single history");
    assert_eq!(one_labels, vec![0]);
    let target8: Vec<u8> = (0..8u8).collect();
    let labels8 = distinguish(&target8, &vec![vec![0u8; 8]; 64]).expect("eight histories");
    assert_eq!(labels8, target8);

    let mut cache = HashMap::new();
    let mut calls = 0usize;
    let mut distinct = BTreeSet::new();
    for num in 1..=5usize {
        let pairs = num * (num - 1) / 2;
        for edges in 0..(1u64 << pairs) {
            check_graph(num, edges, &mut cache);
            distinct.insert((num, edges));
            calls += 1;
        }
    }

    let c5 = cycle_edges(5);
    assert_eq!(c5.count_ones(), 5);
    assert_eq!(check_graph(5, c5, &mut cache), 3);
    let c7 = cycle_edges(7);
    assert_eq!(check_graph(7, c7, &mut cache), 3);
    assert_eq!(check_graph(8, complete_edges(8), &mut cache), 8);
    assert_eq!(check_graph(8, 0, &mut cache), 1);

    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    for num in 6..=8usize {
        let pairs = num * (num - 1) / 2;
        let mask = (1u64 << pairs) - 1;
        for _ in 0..64 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let edges = seed & mask;
            check_graph(num, edges, &mut cache);
            distinct.insert((num, edges));
            calls += 1;
        }
        check_graph(num, complete_edges(num), &mut cache);
        check_graph(num, 0, &mut cache);
        check_graph(num, cycle_edges(num), &mut cache);
        distinct.insert((num, complete_edges(num)));
        distinct.insert((num, 0));
        distinct.insert((num, cycle_edges(num)));
        calls += 3;
    }

    assert_eq!(cache.len(), distinct.len());
    println!(
        "generic distinguish calls={calls} distinct_patterns={} cached_patterns={}",
        distinct.len(),
        cache.len()
    );
}

fn layout_patterns() -> Vec<u64> {
    let partitions = oracle::canonical_partitions();
    let losses = [Loss::Paired, Loss::Independent, Loss::Blackout];
    let mut set = BTreeSet::new();
    for &site0 in &partitions {
        for &site1 in &partitions {
            for &site2 in &partitions {
                let layout = [site0, site1, site2];
                for ready in 0..8u8 {
                    for &loss in &losses {
                        for voter in 0..3usize {
                            set.insert(oracle::channel_edges(layout, ready, loss, voter));
                        }
                    }
                }
            }
        }
    }
    set.into_iter().collect()
}

pub fn joint_order_lower_bounds() {
    let patterns = layout_patterns();
    assert!(!patterns.is_empty() && patterns.len() <= 64);
    assert!(patterns.windows(2).all(|pair| pair[0] < pair[1]));
    let target8: Vec<u8> = (0..8u8).collect();
    let mut cache = HashMap::new();
    let mut calls = 0usize;
    let mut eight_patterns = BTreeSet::new();
    let mut odd_blowup = None;
    let mut odd_observed = None;

    for &pattern in &patterns {
        let chromatic4 = oracle::chromatic(4, pattern, &mut cache);
        let base = rows_for_graph(4, pattern);
        assert_eq!(oracle::induced_edges(&[0, 1, 2, 3], &base), pattern);

        let grouped_payload: Vec<Vec<u8>> = base
            .iter()
            .map(|row| {
                let mut out = Vec::with_capacity(8);
                for _ in 0..2 {
                    out.extend_from_slice(row);
                }
                out
            })
            .collect();
        let interleaved_payload: Vec<Vec<u8>> = base
            .iter()
            .map(|row| {
                let mut out = Vec::with_capacity(8);
                for &value in row {
                    out.push(value);
                    out.push(value);
                }
                out
            })
            .collect();
        let grouped_order: Vec<Vec<u8>> = base
            .iter()
            .map(|row| {
                let mut out = Vec::with_capacity(8);
                for order in 0..2u8 {
                    for &value in row {
                        out.push(value + order * 8);
                    }
                }
                out
            })
            .collect();
        let interleaved_order: Vec<Vec<u8>> = base
            .iter()
            .map(|row| {
                let mut out = Vec::with_capacity(8);
                for &value in row {
                    out.push(value);
                    out.push(value + 8);
                }
                out
            })
            .collect();

        let grouped_payload_edges = oracle::induced_edges(&target8, &grouped_payload);
        let interleaved_payload_edges = oracle::induced_edges(&target8, &interleaved_payload);
        let order_edges = oracle::induced_edges(&target8, &grouped_order);
        let interleaved_order_edges = oracle::induced_edges(&target8, &interleaved_order);

        let grouped_payload_least = check_distinguish_case(&target8, &grouped_payload, &mut cache);
        let interleaved_payload_least =
            check_distinguish_case(&target8, &interleaved_payload, &mut cache);
        let grouped_order_least = check_distinguish_case(&target8, &grouped_order, &mut cache);
        let interleaved_order_least =
            check_distinguish_case(&target8, &interleaved_order, &mut cache);
        assert_eq!(grouped_payload_least, interleaved_payload_least);
        assert_eq!(grouped_order_least, interleaved_order_least);
        assert_eq!(grouped_order_least, chromatic4);
        assert_eq!(interleaved_order_least, chromatic4);

        eight_patterns.insert(grouped_payload_edges);
        eight_patterns.insert(interleaved_payload_edges);
        eight_patterns.insert(order_edges);
        eight_patterns.insert(interleaved_order_edges);
        if pattern.count_ones() == 3 && chromatic4 == 3 {
            odd_blowup = Some(grouped_payload_least);
            odd_observed = Some(grouped_order_least);
        }
        calls += 4;
    }

    assert!(odd_blowup.is_some());
    assert_eq!(odd_blowup, Some(6));
    assert_eq!(odd_observed, Some(3));
    println!(
        "joint order patterns={} calls={calls} eight_history_patterns={} triangle_blowup={odd_blowup:?} triangle_order_observed={odd_observed:?}",
        patterns.len(),
        eight_patterns.len()
    );
}

pub fn targeted_correlations_and_refusals() {
    let paired_loss = Loss::Paired;
    let copied = paired_loss;
    assert_eq!(copied, Loss::Paired);
    assert_ne!(Loss::Paired, Loss::Independent);

    let zero = [[0u8; 4]; 3];
    let bad_channels = [[1, 0, 1, 0], [0, 2, 0, 1], [0, 1, 1, 3], [0, 1, 2, 4]];
    for bad in bad_channels {
        assert!(!oracle::is_canonical(bad));
        for site in 0..3usize {
            let mut layout = zero;
            layout[site] = bad;
            assert!(synthesize(layout, 7, Loss::Paired).is_err());
        }
    }
    for ready in [8u8, 9, 255] {
        assert!(synthesize(zero, ready, Loss::Paired).is_err());
    }

    let constant = [[0u8; 4]; 3];
    for ready in [0u8, 1, 7] {
        for loss in [Loss::Paired, Loss::Independent, Loss::Blackout] {
            let encoding = synthesize(constant, ready, loss).expect("constant layout");
            for voter in 0..3usize {
                assert_eq!(oracle::alphabet(&encoding.vote[voter]), 4);
                assert_eq!(encoding.bits[voter], 2);
                for state in 0..4u8 {
                    let symbol = encoding.vote[voter][state as usize];
                    assert_eq!(encoding.decode(voter, symbol, [None; 3]).ok(), Some(state));
                }
            }
        }
    }

    let identity = [[0, 1, 2, 3]; 3];
    for loss in [Loss::Paired, Loss::Independent] {
        let encoding = synthesize(identity, 7, loss).expect("identity layout");
        for voter in 0..3usize {
            assert_eq!(oracle::alphabet(&encoding.vote[voter]), 1);
            assert_eq!(encoding.bits[voter], 0);
            assert_eq!(encoding.vote[voter], [0; 4]);
            assert!(encoding.decode(voter, 0, [None; 3]).is_err());
            for site in 0..3usize {
                for state in 0..4u8 {
                    let mut fragments = [None; 3];
                    fragments[site] = Some(identity[site][state as usize]);
                    assert_eq!(encoding.decode(voter, 0, fragments).ok(), Some(state));
                }
            }
        }
    }
    let black = synthesize(identity, 7, Loss::Blackout).expect("blackout");
    for voter in 0..3usize {
        assert_eq!(oracle::alphabet(&black.vote[voter]), 4);
        assert_eq!(black.bits[voter], 2);
        for state in 0..4u8 {
            let symbol = black.vote[voter][state as usize];
            assert_eq!(black.decode(voter, symbol, [None; 3]).ok(), Some(state));
        }
    }

    let correlated = [[0, 1, 0, 1], [0, 0, 1, 1], [0, 0, 1, 1]];
    let paired = synthesize(correlated, 7, Loss::Paired).expect("paired");
    let independent = synthesize(correlated, 7, Loss::Independent).expect("independent");
    let blackout = synthesize(correlated, 7, Loss::Blackout).expect("blackout");
    assert_eq!(oracle::alphabet(&paired.vote[0]), 1);
    assert_eq!(oracle::alphabet(&independent.vote[0]), 2);
    assert_eq!(oracle::alphabet(&blackout.vote[0]), 4);
    assert_eq!(blackout.bits, [2; 3]);
    for vote in &blackout.vote {
        assert_eq!(oracle::alphabet(vote), 4);
    }
    assert!(paired.decode(0, 0, [None, Some(0), None]).is_err());
    assert_eq!(paired.decode(0, 0, [Some(0), Some(0), None]).ok(), Some(0));
    for state in 0..4u8 {
        let symbol = independent.vote[0][state as usize];
        let full = [
            Some(correlated[0][state as usize]),
            Some(correlated[1][state as usize]),
            None,
        ];
        assert_eq!(independent.decode(0, symbol, full).ok(), Some(state));
        assert_eq!(
            independent.decode(0, symbol, [None; 3]).ok(),
            oracle::decode_expect(&independent.vote[0], correlated, symbol, [None; 3]).ok()
        );
    }

    let sparse = synthesize(identity, 1, Loss::Paired).expect("sparse");
    assert!(sparse.decode(0, 0, [None, Some(1), None]).is_err());
    assert_eq!(sparse.decode(0, 0, [Some(1), None, None]).ok(), Some(1));
    let full = synthesize(identity, 7, Loss::Blackout).expect("full");
    assert!(full.decode(3, 0, [None; 3]).is_err());
    assert!(full.decode(usize::MAX, 0, [None; 3]).is_err());
    assert!(full.decode(0, 4, [None; 3]).is_err());
    assert!(full.decode(0, 255, [None; 3]).is_err());
    assert!(full.decode(0, 0, [Some(1), Some(2), Some(3)]).is_err());
}
