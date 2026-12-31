use super::*;

fn array(values: &[u64]) -> u64 {
    values.iter().sum::<u64>() + values.len() as u64 + 1
}

fn ranges(layout: usize) -> &'static [(usize, usize)] {
    match layout {
        0 => &[(0, 3)],
        1 => &[(0, 1), (1, 3)],
        2 => &[(0, 2), (2, 3)],
        _ => &[(0, 1), (1, 2), (2, 3)],
    }
}

fn unit_of(layout: usize, decision: usize) -> usize {
    match layout {
        0 => 0,
        1 => usize::from(decision > 0),
        2 => usize::from(decision > 1),
        _ => decision,
    }
}

fn cut_size(lengths: &[u64; 3], layout: usize) -> u64 {
    ranges(layout)
        .iter()
        .map(|&(a, b)| array(&lengths[a..b]))
        .sum()
}

fn part_size(lengths: &[u64; 3], layout: usize, unit: usize) -> u64 {
    let (a, b) = ranges(layout)[unit];
    array(&lengths[a..b])
}

fn partitions(count: usize) -> Vec<Vec<usize>> {
    fn walk(count: usize, at: usize, cur: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if at == count {
            out.push(cur.clone());
            return;
        }
        let mut size = 1;
        while at + size <= count && size * 3 <= 8 {
            cur.push(size);
            walk(count, at + size, cur, out);
            cur.pop();
            size += 1;
        }
    }
    let mut out = Vec::new();
    walk(count, 0, &mut Vec::new(), &mut out);
    out
}

fn brute(original: usize, sizes: &[[u64; 3]], demands: &[Vec<u64>], bases: &[u64]) -> Report {
    let count = demands.len();
    assert_eq!(original + count, sizes.len());
    let mut reads = [0u64; 4];
    let mut calls = [0u64; 4];
    let mut publish = [0u64; 4];

    for demand in demands {
        for layout in 0..4 {
            let mut seen: Vec<(usize, usize)> = Vec::new();
            for &p in demand {
                let index = (p - 1) as usize;
                let key = (index / 3, unit_of(layout, index % 3));
                if !seen.contains(&key) {
                    seen.push(key);
                    calls[layout] += 1;
                    reads[layout] += part_size(&sizes[key.0], layout, key.1);
                }
            }
        }
    }
    for lengths in &sizes[original..] {
        for (layout, cost) in publish.iter_mut().enumerate() {
            *cost += 4 * cut_size(lengths, layout);
        }
    }

    let mut relaxed = 0u64;
    let mut strict = 0u64;
    let mut relaxed_parts = [0u64; 4];
    for (triple, lengths) in sizes.iter().enumerate() {
        let mut rel = [0u64; 4];
        let mut str = [0u64; 4];
        for layout in 0..4 {
            let pub_cost = if triple >= original {
                4 * cut_size(lengths, layout)
            } else {
                0
            };
            let mut rel_reads = 0u64;
            let mut str_reads = 0u64;
            for demand in demands {
                let mut decisions: Vec<usize> = Vec::new();
                for &p in demand {
                    let index = (p - 1) as usize;
                    if index / 3 == triple && !decisions.contains(&(index % 3)) {
                        decisions.push(index % 3);
                    }
                }
                if decisions.is_empty() {
                    continue;
                }
                let mut units: Vec<usize> = Vec::new();
                for &decision in &decisions {
                    let unit = unit_of(layout, decision);
                    if !units.contains(&unit) {
                        units.push(unit);
                    }
                }
                for unit in units {
                    rel_reads += part_size(lengths, layout, unit);
                }
                for unit in 0..ranges(layout).len() {
                    str_reads += part_size(lengths, layout, unit);
                }
            }
            rel[layout] = rel_reads + pub_cost;
            str[layout] = str_reads + pub_cost;
        }
        let rel_best = (0..4).min_by_key(|&l| (rel[l], l)).unwrap();
        let str_best = (0..4).min_by_key(|&l| (str[l], l)).unwrap();
        relaxed += rel[rel_best];
        strict += str[str_best];
        relaxed_parts[rel_best] += 1;
    }

    let mut illegal_best = (u64::MAX, u64::MAX);
    let mut legal_best = u64::MAX;
    for part in partitions(count) {
        let mut at = 0usize;
        let mut cost = 0u64;
        let mut joins = 0u64;
        let mut legal_ok = true;
        for &size in &part {
            joins += (size - 1) as u64;
            let threshold = 3 * (original + at) as u64;
            for &base in &bases[at + 1..at + size] {
                if base > threshold {
                    legal_ok = false;
                }
            }
            let mut seen: Vec<usize> = Vec::new();
            for group in &demands[at..at + size] {
                for &p in group {
                    let triple = ((p - 1) as usize) / 3;
                    if !seen.contains(&triple) {
                        seen.push(triple);
                    }
                }
            }
            for triple in seen {
                cost += array(&sizes[triple]);
            }
            at += size;
        }
        if (cost, joins) < illegal_best {
            illegal_best = (cost, joins);
        }
        if legal_ok && cost < legal_best {
            legal_best = cost;
        }
    }

    Report {
        reads,
        calls,
        publish,
        relaxed,
        strict,
        relaxed_parts,
        legal: legal_best,
        illegal: illegal_best.0,
        joins: illegal_best.1,
    }
}

fn check_against_brute(original: usize, sizes: &[[u64; 3]], demands: &[Vec<u64>], bases: &[u64]) {
    assert_eq!(
        measure(original, sizes, demands, bases),
        brute(original, sizes, demands, bases)
    );
}

#[test]
fn sizing_duplicates_and_partitions() {
    let sizes = [[1, 10, 1], [2, 3, 4]];
    let report = measure(1, &sizes, &[vec![1, 1]], &[3]);
    assert_eq!(report.reads, [16, 3, 14, 3]);
    assert_eq!(report.calls, [1, 1, 1, 1]);
    assert_eq!(report.publish, [52, 56, 56, 60]);
    assert_eq!(report.relaxed, 55);
    assert_eq!(report.strict, 68);
    assert_eq!(report.relaxed_parts, [1, 1, 0, 0]);
    assert_eq!(report.legal, 16);
    assert_eq!(report.illegal, 16);
    assert_eq!(report.joins, 0);
    check_against_brute(1, &sizes, &[vec![1, 1]], &[3]);
}

#[test]
fn delayed_caller_and_base_threshold() {
    let sizes = [[1, 1, 1], [1, 1, 1], [1, 1, 1]];
    let demands = vec![vec![1], vec![1]];
    let normal = measure(1, &sizes, &demands, &[3, 6]);
    assert_eq!((normal.legal, normal.illegal, normal.joins), (14, 7, 1));
    let equal = measure(1, &sizes, &demands, &[3, 3]);
    assert_eq!((equal.legal, equal.illegal, equal.joins), (7, 7, 1));
    let older = measure(1, &sizes, &demands, &[3, 2]);
    assert_eq!((older.legal, older.illegal, older.joins), (7, 7, 1));
    let one_past = measure(1, &sizes, &demands, &[3, 4]);
    assert_eq!(
        (one_past.legal, one_past.illegal, one_past.joins),
        (14, 7, 1)
    );
    check_against_brute(1, &sizes, &demands, &[3, 6]);
    check_against_brute(1, &sizes, &demands, &[3, 3]);
}

#[test]
fn window_cap_and_tie_joins() {
    let sizes = [[1, 1, 1]; 4];
    let cap = measure(1, &sizes, &[vec![1], vec![1], vec![1]], &[3, 3, 3]);
    assert_eq!((cap.legal, cap.illegal, cap.joins), (14, 14, 1));
    check_against_brute(1, &sizes, &[vec![1], vec![1], vec![1]], &[3, 3, 3]);

    let disjoint = measure(1, &sizes[..3], &[vec![1], vec![4]], &[3, 6]);
    assert_eq!(
        (disjoint.legal, disjoint.illegal, disjoint.joins),
        (14, 14, 0)
    );
    check_against_brute(1, &sizes[..3], &[vec![1], vec![4]], &[3, 6]);
}

#[test]
fn exhaustive_small_shapes() {
    let shapes = [
        [[2u64, 5, 1], [3, 1, 7], [4, 2, 6]],
        [[1, 1, 1], [1, 1, 1], [1, 1, 1]],
    ];
    for sizes in shapes {
        for bases in [[3u64, 6], [3, 3], [3, 1], [2, 2]] {
            let n0 = bases[0] as usize;
            let n1 = bases[1] as usize;
            for mask0 in 0..(1usize << n0) {
                for mask1 in 0..(1usize << n1) {
                    let mut d0: Vec<u64> = (0..n0)
                        .filter(|i| mask0 & (1 << i) != 0)
                        .map(|i| (i + 1) as u64)
                        .collect();
                    if mask0 & 1 == 1
                        && let Some(&first) = d0.first()
                    {
                        d0.push(first);
                    }
                    let mut d1: Vec<u64> = (0..n1)
                        .filter(|i| mask1 & (1 << i) != 0)
                        .map(|i| (i + 1) as u64)
                        .collect();
                    if mask1 & 2 != 0
                        && let Some(&first) = d1.first()
                    {
                        d1.push(first);
                    }
                    let demands = vec![d0, d1];
                    check_against_brute(1, &sizes, &demands, &bases);
                }
            }
        }
    }
}

#[test]
fn full_shape_empty_demands() {
    let sizes = vec![[1u64; 3]; 514];
    let demands = vec![Vec::new(); 257];
    let bases: Vec<u64> = (0..257).map(|g| 771 + 3 * g as u64).collect();
    let report = analyze(&sizes, &demands, &bases);
    assert_eq!(report.reads, [0; 4]);
    assert_eq!(report.calls, [0; 4]);
    assert_eq!(report.publish, [7196, 8224, 8224, 9252]);
    assert_eq!(report.relaxed, 7196);
    assert_eq!(report.strict, 7196);
    assert_eq!(report.relaxed_parts, [514, 0, 0, 0]);
    assert_eq!((report.legal, report.illegal, report.joins), (0, 0, 0));
}

#[test]
#[should_panic(expected = "demand 4")]
fn rejects_source_after_base() {
    let sizes = [[1u64; 3]; 3];
    let _ = measure(1, &sizes, &[vec![], vec![1, 4]], &[3, 3]);
}

#[test]
#[should_panic(expected = "base 7")]
fn rejects_base_after_preceding() {
    let sizes = [[1u64; 3]; 3];
    let _ = measure(1, &sizes, &[vec![], vec![]], &[3, 7]);
}

#[test]
#[should_panic(expected = "771 + 3*g")]
fn rejects_nonformula_base() {
    let sizes = vec![[1u64; 3]; 514];
    let demands = vec![Vec::new(); 257];
    let mut bases: Vec<u64> = (0..257).map(|g| 771 + 3 * g as u64).collect();
    bases[0] = 772;
    let _ = analyze(&sizes, &demands, &bases);
}
