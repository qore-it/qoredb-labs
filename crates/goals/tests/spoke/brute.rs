//! Independent exhaustive small-graph checks and raw-copy subset minimization.

use crate::gf16::SITES;
use crate::model::{Graph, Role, Symbol, plan_cache, symbol_mask, verify_plan};
use std::collections::HashSet;

pub struct BruteStats {
    pub graphs: usize,
    pub role_pairs: u64,
    pub subsets_checked: u64,
    pub lost_parity_pairs: u64,
    pub reads_matched: bool,
    pub max_load_matched: bool,
}
pub struct SmallGraphStats {
    pub max_vertices: usize,
    pub labeled_graphs: usize,
    pub ordered_pair_checks: u64,
    pub coefficient_checks: u64,
    pub equality_graphs: usize,
    pub brute: BruteStats,
}
fn span_contains(copies: &[(usize, u16)], subset: u32, targets: &[u16]) -> bool {
    let mut basis = [0u16; 16];
    for (i, &(_, vector)) in copies.iter().enumerate() {
        if subset & (1u32 << i) == 0 {
            continue;
        }
        let mut value = vector;
        while value != 0 {
            let bit = value.ilog2() as usize;
            if basis[bit] == 0 {
                basis[bit] = value;
                break;
            }
            value ^= basis[bit];
        }
    }
    targets.iter().all(|&target| {
        let mut value = target;
        while value != 0 {
            let bit = value.ilog2() as usize;
            if basis[bit] == 0 {
                return false;
            }
            value ^= basis[bit];
        }
        true
    })
}
fn brute_raw(graph: &Graph, lost: Role, second: Role) -> (usize, usize, u64) {
    if matches!(lost, Role::Empty) {
        return (0, 0, 1);
    }
    let k = graph.k();
    let targets: Vec<u16> = graph
        .stored_symbols(lost)
        .into_iter()
        .map(|s| symbol_mask(s, k))
        .collect();
    let mut copies = Vec::new();
    let blocked = |v: usize| {
        matches!(lost, Role::Vertex(x) if x == v) || matches!(second, Role::Vertex(x) if x == v)
    };
    for (edge, &(a, b)) in graph.edges.iter().enumerate() {
        let vector = symbol_mask(Symbol::Edge(edge), k);
        for vertex in [a, b] {
            if !blocked(vertex) {
                copies.push((vertex, vector));
            }
        }
    }
    if !matches!(lost, Role::Parity) && !matches!(second, Role::Parity) {
        copies.push((graph.parity_site, symbol_mask(Symbol::Parity, k)));
    }
    let (mut best_reads, mut best_load) = (usize::MAX, usize::MAX);
    let total = 1u64 << copies.len();
    for subset in 0..total {
        let size = subset.count_ones() as usize;
        if size > best_reads || !span_contains(&copies, subset as u32, &targets) {
            continue;
        }
        let mut loads = [0usize; SITES];
        let mut load = 0usize;
        for (i, &(site, _)) in copies.iter().enumerate() {
            if subset & (1u64 << i) != 0 {
                loads[site] += 1;
                load = load.max(loads[site]);
            }
        }
        if size < best_reads || (size == best_reads && load < best_load) {
            best_reads = size;
            best_load = load;
        }
    }
    assert!(best_reads != usize::MAX);
    (best_reads, best_load, total)
}
fn role_key_set(graph: &Graph) -> Vec<(Role, Role)> {
    let mut seen = HashSet::new();
    let mut keys = Vec::new();
    for lost_pos in 0..SITES {
        for second_pos in 0..SITES {
            if lost_pos == second_pos {
                continue;
            }
            let key = (graph.role_at(lost_pos), graph.role_at(second_pos));
            if seen.insert(key) {
                keys.push(key);
            }
        }
    }
    keys
}
pub fn exhaustive_small_graphs() -> SmallGraphStats {
    let max_vertices = 5;
    let mut out = SmallGraphStats {
        max_vertices,
        labeled_graphs: 0,
        ordered_pair_checks: 0,
        coefficient_checks: 0,
        equality_graphs: 0,
        brute: BruteStats {
            graphs: 0,
            role_pairs: 0,
            subsets_checked: 0,
            lost_parity_pairs: 0,
            reads_matched: true,
            max_load_matched: true,
        },
    };
    for n in 2..=max_vertices {
        let possible: Vec<(usize, usize)> = (0..n)
            .flat_map(|a| (a + 1..n).map(move |b| (a, b)))
            .collect();
        for mask in 0usize..1 << possible.len() {
            let edges: Vec<_> = possible
                .iter()
                .enumerate()
                .filter_map(|(i, &e)| (mask & (1 << i) != 0).then_some(e))
                .collect();
            let degrees: Vec<usize> = (0..n)
                .map(|v| edges.iter().filter(|&&(a, b)| a == v || b == v).count())
                .collect();
            if degrees.contains(&0) {
                continue;
            }
            let graph = Graph::new(n, edges);
            let k = graph.k();
            out.labeled_graphs += 1;
            let cache = plan_cache(&graph);
            let mut verified = HashSet::new();
            let mut total_reads = 0usize;
            for lost_pos in 0..SITES {
                for second_pos in 0..SITES {
                    if lost_pos == second_pos {
                        continue;
                    }
                    out.ordered_pair_checks += 1;
                    let key = (graph.role_at(lost_pos), graph.role_at(second_pos));
                    let plan = &cache[&key];
                    total_reads += plan.reads;
                    if verified.insert(key) {
                        out.coefficient_checks += verify_plan(&graph, key.0, key.1, plan).1 as u64;
                    }
                }
            }
            let (sum_sq, intersect) = (graph.degree_squares(), graph.intersecting_edge_pairs());
            assert_eq!(sum_sq, 2 * intersect + 2 * k);
            assert_eq!(total_reads, 2 * k * k + 45 * k - sum_sq);
            assert_eq!(total_reads, 2 * k * k + 43 * k - 2 * intersect);
            let lower = k * k + 44 * k;
            assert!(total_reads >= lower);
            let equality = total_reads == lower;
            assert_eq!(equality, intersect == k * (k - 1) / 2);
            if equality {
                assert!((0..n).any(|v| graph.degree(v) == k) || (k == 3 && n == 3));
                out.equality_graphs += 1;
            }
            if n <= 4 {
                out.brute.graphs += 1;
                for key in role_key_set(&graph) {
                    let (reads, load, subsets) = brute_raw(&graph, key.0, key.1);
                    out.brute.role_pairs += 1;
                    out.brute.subsets_checked += subsets;
                    out.brute.lost_parity_pairs += matches!(key.0, Role::Parity) as u64;
                    out.brute.reads_matched &= reads == cache[&key].reads;
                    out.brute.max_load_matched &= load == cache[&key].max_load;
                }
            }
        }
    }
    assert!(
        out.brute.reads_matched && out.brute.max_load_matched && out.brute.lost_parity_pairs > 0
    );
    out
}
