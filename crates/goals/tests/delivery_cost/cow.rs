use super::model::{HOT_LIMIT, K, Pattern, WIRE_LIMIT, log2_n, positions, targets};

fn max_internal_nodes(n: usize) -> usize {
    let level = log2_n(n);
    (1..=level).map(|l| K.min(n >> l)).sum()
}

fn internal_nodes(n: usize, owners: &[usize; K]) -> usize {
    let level = log2_n(n);
    let mut total = 0usize;
    for l in 1..=level {
        let mut distinct = [usize::MAX; K];
        let mut count = 0usize;
        for &owner in owners {
            let node = owner >> l;
            if !distinct[..count].contains(&node) {
                distinct[count] = node;
                count += 1;
            }
        }
        total += count;
    }
    total
}

#[derive(Clone, Debug)]
pub struct CowSummary {
    pub leaf_replacements: u128,
    pub leaf_replacement_bytes: u128,
    pub distinct_internal_nodes: u128,
    pub internal_node_bytes: u128,
    pub update_bytes: u128,
    pub peak_update_bytes: u128,
    pub update_failing_hot: u64,
    pub update_failing_wire: u64,
    pub combined_failing_hot: u64,
    pub combined_failing_wire: u64,
}

pub fn cow_summary(n: usize, pattern: Pattern, grant: u128) -> CowSummary {
    let p = positions(n);
    let level = log2_n(n) as usize;
    let max_nodes = max_internal_nodes(n);
    let mut distinct_internal = 0u128;
    let mut update_sum = 0u128;
    let mut peak_update = 0u128;
    let mut update_fail_hot = 0u64;
    let mut update_fail_wire = 0u64;
    let mut combined_fail_hot = 0u64;
    let mut combined_fail_wire = 0u64;
    for position in 0..p {
        let owners = targets(n, pattern, position);
        let nodes = internal_nodes(n, &owners);
        assert!((level..=max_nodes).contains(&nodes));
        distinct_internal += nodes as u128;
        let update = u128::from((K + nodes) as u64) * 32;
        update_sum += update;
        peak_update = peak_update.max(update);
        if update > HOT_LIMIT {
            update_fail_hot += 1;
        }
        if update > WIRE_LIMIT {
            update_fail_wire += 1;
        }
        if grant + update > HOT_LIMIT {
            combined_fail_hot += 1;
        }
        if grant + update > WIRE_LIMIT {
            combined_fail_wire += 1;
        }
    }
    let leaves = u128::from(K as u64) * p as u128;
    assert_eq!(update_sum, (leaves + distinct_internal) * 32);
    let max_update = u128::from((K + max_nodes) as u64) * 32;
    assert!(peak_update <= max_update);
    CowSummary {
        leaf_replacements: leaves,
        leaf_replacement_bytes: leaves * 32,
        distinct_internal_nodes: distinct_internal,
        internal_node_bytes: distinct_internal * 32,
        update_bytes: update_sum,
        peak_update_bytes: peak_update,
        update_failing_hot: update_fail_hot,
        update_failing_wire: update_fail_wire,
        combined_failing_hot: combined_fail_hot,
        combined_failing_wire: combined_fail_wire,
    }
}
