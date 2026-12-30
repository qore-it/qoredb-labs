//! Layout constructors and rotation-wide exact repair accounting.

use crate::gf16::{SITES, inverse};
use crate::model::{Graph, Plan, Role, plan_cache, verify_plan};
use std::collections::HashMap;

pub struct LayoutEvaluation {
    pub graph: Graph,
    pub cache: HashMap<(Role, Role), Plan>,
    pub stored_symbols: usize,
    pub base_total_reads: usize,
    pub base_total_writes: usize,
    pub max_repair_reads: usize,
    pub max_repair_writes: usize,
    pub max_helper_load: usize,
    pub peak_directed_link: usize,
    pub worst_single_symbol_degraded_reads: usize,
    pub direct_symbol_reads: usize,
    pub lost_parity_cases: usize,
    pub lost_parity_reads_total: usize,
    pub lost_parity_max_helper_load: usize,
    pub rotation_loss_observations: u64,
    pub site_storage_min: usize,
    pub site_storage_max: usize,
    pub expected_site_storage_sum: usize,
    pub plan_target_checks: u64,
    pub plan_coefficient_checks: u64,
}
pub fn star_graph(k: usize) -> Graph {
    assert!((2..=14).contains(&k));
    Graph::new(k + 1, (0..k).map(|leaf| (0, leaf + 1)).collect())
}
pub fn triangle_graph() -> Graph {
    Graph::new(3, vec![(0, 1), (1, 2), (2, 0)])
}
pub fn complete_graph(vertices: usize) -> Graph {
    Graph::new(
        vertices,
        (0..vertices)
            .flat_map(|a| (a + 1..vertices).map(move |b| (a, b)))
            .collect(),
    )
}
pub fn evaluate_layout(graph: Graph, rotations: &[[u8; SITES]]) -> LayoutEvaluation {
    let k = graph.k();
    let stored = 2 * k + 1;
    let cache = plan_cache(&graph);
    let (mut plan_target_checks, mut plan_coefficient_checks) = (0u64, 0u64);
    for (&(lost, second), plan) in &cache {
        let (targets, coeffs) = verify_plan(&graph, lost, second, plan);
        plan_target_checks += targets as u64;
        plan_coefficient_checks += coeffs as u64;
    }
    let (mut base_total_reads, mut base_total_writes) = (0usize, 0usize);
    let (mut max_repair_reads, mut max_repair_writes, mut max_helper_load) = (0, 0, 0);
    let (mut worst_degraded, mut direct_reads) = (0, usize::MAX);
    let (mut lost_parity_cases, mut lost_parity_reads_total, mut lost_parity_max_helper_load) =
        (0, 0, 0);
    for lost_pos in 0..SITES {
        for second_pos in 0..SITES {
            if lost_pos == second_pos {
                continue;
            }
            let (lost, second) = (graph.role_at(lost_pos), graph.role_at(second_pos));
            let plan = &cache[&(lost, second)];
            base_total_reads += plan.reads;
            base_total_writes += plan.writes;
            max_repair_reads = max_repair_reads.max(plan.reads);
            max_repair_writes = max_repair_writes.max(plan.writes);
            max_helper_load = max_helper_load.max(plan.max_load);
            if matches!(lost, Role::Parity) {
                lost_parity_cases += 1;
                lost_parity_reads_total += plan.reads;
                lost_parity_max_helper_load = lost_parity_max_helper_load.max(plan.max_load);
            }
            let blocked = |v: usize| {
                matches!(lost, Role::Vertex(x) if x == v)
                    || matches!(second, Role::Vertex(x) if x == v)
            };
            for &(a, b) in &graph.edges {
                let reads = if blocked(a) && blocked(b) {
                    assert!(!matches!(lost, Role::Parity) && !matches!(second, Role::Parity));
                    k
                } else {
                    1
                };
                worst_degraded = worst_degraded.max(reads);
                direct_reads = direct_reads.min(reads);
            }
            let parity_reads = if matches!(lost, Role::Parity) || matches!(second, Role::Parity) {
                k
            } else {
                1
            };
            worst_degraded = worst_degraded.max(parity_reads);
            direct_reads = direct_reads.min(parity_reads);
        }
    }
    assert_eq!(
        base_total_reads,
        2 * k * k + 45 * k - graph.degree_squares()
    );
    assert_eq!(
        base_total_reads,
        2 * k * k + 43 * k - 2 * graph.intersecting_edge_pairs()
    );
    assert_eq!(base_total_writes, 15 * stored);
    assert_eq!(
        (
            worst_degraded,
            direct_reads,
            lost_parity_cases,
            lost_parity_reads_total
        ),
        (k, 1, 15, 15 * k)
    );
    let (mut site_storage, mut pair_reads, mut pair_writes) = (
        [0usize; SITES],
        [[0usize; SITES]; SITES],
        [[0usize; SITES]; SITES],
    );
    let (mut pair_max_reads, mut pair_max_writes) =
        ([[0usize; SITES]; SITES], [[0usize; SITES]; SITES]);
    let mut observations = 0u64;
    // Group by the same failed pair, destination and helper for the
    // entire rotation. The per-stripe maxima need not coincide.
    let mut links = [[[0usize; SITES]; SITES]; SITES];
    for perm in rotations {
        let inv = inverse(perm);
        for (site, total) in site_storage.iter_mut().enumerate() {
            *total += graph
                .stored_symbols(graph.role_at(inv[site] as usize))
                .len();
        }
        for lost_pos in 0..SITES {
            for second_pos in 0..SITES {
                if lost_pos == second_pos {
                    continue;
                }
                let (lost, second) = (
                    graph.role_at(inv[lost_pos] as usize),
                    graph.role_at(inv[second_pos] as usize),
                );
                let plan = &cache[&(lost, second)];
                for copy in &plan.read_copies {
                    let helper = perm[copy.helper_pos] as usize;
                    assert_ne!(helper, lost_pos);
                    assert_ne!(helper, second_pos);
                    links[lost_pos][second_pos][helper] += 1;
                }
                pair_reads[lost_pos][second_pos] += plan.reads;
                pair_writes[lost_pos][second_pos] += plan.writes;
                pair_max_reads[lost_pos][second_pos] =
                    pair_max_reads[lost_pos][second_pos].max(plan.reads);
                pair_max_writes[lost_pos][second_pos] =
                    pair_max_writes[lost_pos][second_pos].max(plan.writes);
                observations += 1;
            }
        }
    }
    let expected_site_storage_sum = 15 * stored;
    let mut peak_directed_link = 0;
    assert!(
        site_storage
            .iter()
            .all(|&total| total == expected_site_storage_sum)
    );
    for lost_pos in 0..SITES {
        for second_pos in 0..SITES {
            if lost_pos != second_pos {
                let delivered = &links[lost_pos][second_pos];
                assert_eq!(delivered.iter().sum::<usize>(), base_total_reads);
                assert_eq!((delivered[lost_pos], delivered[second_pos]), (0, 0));
                peak_directed_link = peak_directed_link.max(*delivered.iter().max().unwrap());
                assert_eq!(
                    (
                        pair_reads[lost_pos][second_pos],
                        pair_writes[lost_pos][second_pos],
                        pair_max_reads[lost_pos][second_pos],
                        pair_max_writes[lost_pos][second_pos]
                    ),
                    (
                        base_total_reads,
                        base_total_writes,
                        max_repair_reads,
                        max_repair_writes
                    )
                );
            }
        }
    }
    LayoutEvaluation {
        graph,
        cache,
        stored_symbols: stored,
        base_total_reads,
        base_total_writes,
        max_repair_reads,
        max_repair_writes,
        max_helper_load,
        peak_directed_link,
        worst_single_symbol_degraded_reads: worst_degraded,
        direct_symbol_reads: direct_reads,
        lost_parity_cases,
        lost_parity_reads_total,
        lost_parity_max_helper_load,
        rotation_loss_observations: observations,
        site_storage_min: *site_storage.iter().min().expect("sites"),
        site_storage_max: *site_storage.iter().max().expect("sites"),
        expected_site_storage_sum,
        plan_target_checks,
        plan_coefficient_checks,
    }
}
