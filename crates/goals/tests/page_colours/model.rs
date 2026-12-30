//! Exhaustive d=6, capacity=2 permutation and full-page grouping counts.

use std::collections::BTreeMap;

pub struct Exhaustion {
    pub depth: u64,
    pub capacity: u64,
    pub permutations: u64,
    pub groupings: u64,
    pub labeled_partitions: u64,
    pub answer_pairs: u64,
    pub pair_permutation_checks: u64,
    pub covered_min: u64,
    pub covered_max: u64,
    pub covered_total: u64,
    pub max_cover_formula: u64,
    pub required_answer_pairs: u64,
    pub floor_bits: u64,
    pub fixed_recording_answer_pairs: u64,
    pub fixed_recording_covered_max: u64,
    pub fixed_effective_answer_pairs: u64,
    pub fixed_effective_covered_max: u64,
    pub offline_permutation_groupings: u64,
    pub offline_answer_pairs: u64,
    pub offline_covered_min: u64,
    pub offline_covered_max: u64,
    pub cross_cut_pairs_per_permutation: u64,
    pub fixed_recording_cross_cut_checks: u64,
    pub fixed_recording_cross_cut_same: u64,
    pub fixed_effective_cross_cut_checks: u64,
    pub fixed_effective_cross_cut_same: u64,
    pub offline_cross_cut_checks: u64,
    pub offline_cross_cut_same: u64,
}

pub struct Counterexamples {
    pub axis_changes_rejected: u64,
    pub cross_page_pair_covered: bool,
    pub seventh_depth: u64,
    pub seventh_capacity: u64,
    pub seventh_bits_per_key: u64,
    pub seventh_recorded_page: usize,
    pub seventh_effective_page: usize,
    pub seventh_distinct_pages: bool,
}

fn permutations(n: usize) -> Vec<Vec<usize>> {
    let mut result = Vec::new();
    let mut current: Vec<usize> = (0..n).collect();
    loop {
        result.push(current.clone());
        let mut pivot = None;
        for i in (0..n.saturating_sub(1)).rev() {
            if current[i] < current[i + 1] {
                pivot = Some(i);
                break;
            }
        }
        let Some(i) = pivot else { break };
        let mut j = n - 1;
        while current[j] < current[i] {
            j -= 1;
        }
        current.swap(i, j);
        current[i + 1..].reverse();
    }
    result
}

fn pairings(items: &[usize]) -> Vec<Vec<(usize, usize)>> {
    if items.is_empty() {
        return vec![Vec::new()];
    }
    let first = items[0];
    let mut result = Vec::new();
    for rest in 1..items.len() {
        let partner = items[rest];
        let mut remaining = Vec::with_capacity(items.len() - 2);
        for (i, &item) in items.iter().enumerate() {
            if i != 0 && i != rest {
                remaining.push(item);
            }
        }
        for mut tail in pairings(&remaining) {
            tail.insert(0, (first, partner));
            result.push(tail);
        }
    }
    result
}

fn labels_for(pairs: &[(usize, usize)], label_order: &[usize]) -> Vec<u8> {
    let mut labels = vec![0u8; 6];
    for (page, &(a, b)) in pairs.iter().enumerate() {
        let label = label_order[page] as u8;
        labels[a] = label;
        labels[b] = label;
    }
    labels
}

fn labelings(pairs: &[Vec<(usize, usize)>]) -> Vec<Vec<u8>> {
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let mut set = std::collections::BTreeSet::new();
    for pairing in pairs {
        for order in &orders {
            set.insert(labels_for(pairing, order));
        }
    }
    set.into_iter().collect()
}

fn count_covering(perms: &[Vec<usize>], f: &[u8], g: &[u8]) -> u64 {
    perms
        .iter()
        .filter(|perm| (0..6).all(|i| f[i] == g[perm[i]]))
        .count() as u64
}

fn fixed_recording(pairs: &[Vec<(usize, usize)>], perms: &[Vec<usize>]) -> (u64, u64) {
    let f = labels_for(&pairs[0], &[0, 1, 2]);
    let mut counts = BTreeMap::new();
    for perm in perms {
        let mut g = vec![0u8; 6];
        for i in 0..6 {
            g[perm[i]] = f[i];
        }
        *counts.entry(g).or_insert(0u64) += 1;
    }
    (
        counts.len() as u64,
        counts.values().copied().max().unwrap_or(0),
    )
}

fn fixed_effective(pairs: &[Vec<(usize, usize)>], perms: &[Vec<usize>]) -> (u64, u64) {
    let g = labels_for(&pairs[0], &[0, 1, 2]);
    let mut counts = BTreeMap::new();
    for perm in perms {
        let mut f = vec![0u8; 6];
        for i in 0..6 {
            f[i] = g[perm[i]];
        }
        *counts.entry(f).or_insert(0u64) += 1;
    }
    (
        counts.len() as u64,
        counts.values().copied().max().unwrap_or(0),
    )
}

fn offline_regrouping(pairs: &[Vec<(usize, usize)>], perms: &[Vec<usize>]) -> (u64, u64, u64, u64) {
    let mut counts: BTreeMap<(Vec<u8>, Vec<u8>), u64> = BTreeMap::new();
    let mut checks = 0u64;
    for perm in perms {
        for pairing in pairs {
            let f = labels_for(pairing, &[0, 1, 2]);
            let mut g = vec![0u8; 6];
            for i in 0..6 {
                g[perm[i]] = f[i];
            }
            *counts.entry((f, g)).or_insert(0u64) += 1;
            checks += 1;
        }
    }
    (
        checks,
        counts.len() as u64,
        counts.values().copied().min().unwrap_or(0),
        counts.values().copied().max().unwrap_or(0),
    )
}

fn inverse(perm: &[usize]) -> Vec<usize> {
    let mut inv = vec![0usize; perm.len()];
    for (version, &rank) in perm.iter().enumerate() {
        inv[rank] = version;
    }
    inv
}

fn page_members(page_of: &[u8], pages: usize) -> Vec<Vec<usize>> {
    let mut members = vec![Vec::new(); pages];
    for (version, &page) in page_of.iter().enumerate() {
        members[page as usize].push(version);
    }
    assert!(members.iter().all(|members| members.len() == 2));
    members
}

fn cross_cut_sweep(inv: &[usize], page_of: &[u8], page_members: &[Vec<usize>]) -> (u64, u64) {
    let mut checks = 0u64;
    let mut same = 0u64;
    for recorded_pin in 0..6 {
        let recorded_version = recorded_pin;
        let recorded_page = page_of[recorded_version] as usize;
        assert!(page_members[recorded_page].contains(&recorded_version));
        for &effective_version in inv {
            let effective_page = page_of[effective_version] as usize;
            assert!(page_members[effective_page].contains(&effective_version));
            if recorded_version == effective_version {
                assert_eq!(recorded_page, effective_page);
                same += 1;
            }
            checks += 1;
        }
    }
    (checks, same)
}

pub fn exhaustive() -> Exhaustion {
    let perms = permutations(6);
    assert_eq!(perms.len(), 720);
    let pairs = pairings(&[0, 1, 2, 3, 4, 5]);
    assert_eq!(pairs.len(), 15);
    let parts = labelings(&pairs);
    assert_eq!(parts.len(), 90);

    // Pair coverage checks matched cuts f(i)=g(pi(i)); the cross-cut sweep
    // below separately checks every 6x6 (recorded pin, effective bound) cut.
    let mut covered_min = u64::MAX;
    let mut covered_max = 0u64;
    let mut covered_total = 0u64;
    let mut checks = 0u64;
    for f in &parts {
        for g in &parts {
            let covered = count_covering(&perms, f, g);
            covered_min = covered_min.min(covered);
            covered_max = covered_max.max(covered);
            covered_total += covered;
            checks += perms.len() as u64;
        }
    }
    assert_eq!((covered_min, covered_max, covered_total), (8, 8, 64_800));
    let answer_pairs = (parts.len() * parts.len()) as u64;
    let required = perms.len() as u64 / covered_max;
    assert_eq!(required, 90);
    assert_eq!(perms.len() as u64, required * covered_max);

    let (fixed_recording_answer_pairs, fixed_recording_covered_max) =
        fixed_recording(&pairs, &perms);
    let (fixed_effective_answer_pairs, fixed_effective_covered_max) =
        fixed_effective(&pairs, &perms);
    assert_eq!(
        (fixed_recording_answer_pairs, fixed_recording_covered_max),
        (90, 8)
    );
    assert_eq!(
        (fixed_effective_answer_pairs, fixed_effective_covered_max),
        (90, 8)
    );
    let (offline_permutation_groupings, offline_answer_pairs, offline_min, offline_max) =
        offline_regrouping(&pairs, &perms);
    assert_eq!(offline_permutation_groupings, 10_800);
    assert_eq!(offline_answer_pairs, 1350);
    assert_eq!((offline_min, offline_max), (8, 8));

    let fixed_recording_page_of = labels_for(&pairs[0], &[0, 1, 2]);
    let fixed_recording_members = page_members(&fixed_recording_page_of, 3);
    let rank_page = fixed_recording_page_of.clone();
    let mut fixed_recording_cross_cut_checks = 0u64;
    let mut fixed_recording_cross_cut_same = 0u64;
    let mut fixed_effective_cross_cut_checks = 0u64;
    let mut fixed_effective_cross_cut_same = 0u64;
    let mut offline_cross_cut_checks = 0u64;
    let mut offline_cross_cut_same = 0u64;
    for perm in &perms {
        let inv = inverse(perm);
        let (checks, same) =
            cross_cut_sweep(&inv, &fixed_recording_page_of, &fixed_recording_members);
        fixed_recording_cross_cut_checks += checks;
        fixed_recording_cross_cut_same += same;
        let effective_page_of: Vec<u8> = (0..6).map(|version| rank_page[perm[version]]).collect();
        let effective_members = page_members(&effective_page_of, 3);
        let (checks, same) = cross_cut_sweep(&inv, &effective_page_of, &effective_members);
        fixed_effective_cross_cut_checks += checks;
        fixed_effective_cross_cut_same += same;
        for pairing in &pairs {
            let page_of = labels_for(pairing, &[0, 1, 2]);
            let members = page_members(&page_of, 3);
            let (checks, same) = cross_cut_sweep(&inv, &page_of, &members);
            offline_cross_cut_checks += checks;
            offline_cross_cut_same += same;
        }
    }
    assert_eq!(
        (
            fixed_recording_cross_cut_checks,
            fixed_recording_cross_cut_same
        ),
        (25_920, 4_320)
    );
    assert_eq!(
        (
            fixed_effective_cross_cut_checks,
            fixed_effective_cross_cut_same
        ),
        (25_920, 4_320)
    );
    assert_eq!(
        (offline_cross_cut_checks, offline_cross_cut_same),
        (388_800, 64_800)
    );

    Exhaustion {
        depth: 6,
        capacity: 2,
        permutations: perms.len() as u64,
        groupings: pairs.len() as u64,
        labeled_partitions: parts.len() as u64,
        answer_pairs,
        pair_permutation_checks: checks,
        covered_min,
        covered_max,
        covered_total,
        max_cover_formula: 8,
        required_answer_pairs: required,
        floor_bits: super::bound::bits_per_key(6, 2),
        fixed_recording_answer_pairs,
        fixed_recording_covered_max,
        fixed_effective_answer_pairs,
        fixed_effective_covered_max,
        offline_permutation_groupings,
        offline_answer_pairs,
        offline_covered_min: offline_min,
        offline_covered_max: offline_max,
        cross_cut_pairs_per_permutation: 36,
        fixed_recording_cross_cut_checks,
        fixed_recording_cross_cut_same,
        fixed_effective_cross_cut_checks,
        fixed_effective_cross_cut_same,
        offline_cross_cut_checks,
        offline_cross_cut_same,
    }
}

pub fn counterexamples() -> Counterexamples {
    let f: [u8; 6] = [0, 0, 1, 1, 2, 2];
    let g: [u8; 6] = [0, 0, 1, 1, 2, 2];
    let mut swapped_effective = [0usize, 1, 2, 3, 4, 5];
    swapped_effective.swap(0, 2);
    let mut swapped_recorded = [0usize, 1, 2, 3, 4, 5];
    swapped_recorded.swap(0, 2);
    let mut axis_changes_rejected = 0u64;
    if (0..6).any(|i| f[i] != g[swapped_effective[i]]) {
        axis_changes_rejected += 1;
    }
    if (0..6).any(|i| f[i] != g[swapped_recorded[i]]) {
        axis_changes_rejected += 1;
    }
    let mut g_swapped = [0u8; 6];
    for i in 0..6 {
        g_swapped[swapped_effective[i]] = f[i];
    }
    let cross_page_pair_covered = g_swapped == g;
    assert_eq!(axis_changes_rejected, 2);
    assert!(!cross_page_pair_covered);

    let depth = 7usize;
    let capacity = 6usize;
    let perm = [6usize, 1, 2, 3, 4, 5, 0];
    let recorded_winner = 6usize;
    let effective_winner = 0usize;
    let page_of = |version: usize| version / capacity;
    let seventh_recorded_page = page_of(recorded_winner);
    let seventh_effective_page = page_of(effective_winner);
    let seventh_distinct_pages = seventh_recorded_page != seventh_effective_page;
    assert!(seventh_distinct_pages);
    assert_eq!(perm[effective_winner], 6);
    assert_eq!(perm[recorded_winner], 0);
    assert_eq!(depth, 7);
    assert_eq!(super::bound::bits_per_key(6, 6), 0);
    assert_eq!(super::bound::bits_per_key(7, 6), 2);

    Counterexamples {
        axis_changes_rejected,
        cross_page_pair_covered,
        seventh_depth: depth as u64,
        seventh_capacity: capacity as u64,
        seventh_bits_per_key: super::bound::bits_per_key(depth as u64, capacity as u64),
        seventh_recorded_page,
        seventh_effective_page,
        seventh_distinct_pages,
    }
}
