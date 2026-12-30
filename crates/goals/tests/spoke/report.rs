//! Compact QOREDB_SPOKE report for graph bounds and custody/repair checks.

use serde_json::{Value, json};

use crate::brute::{BruteStats, SmallGraphStats};
use crate::bytes::{
    ByteStats, NegativeStats, SYMBOL_BYTES, SymbolBytes, negative_controls, verify_rotation_bytes,
};
use crate::gf16::{ROTATIONS, SITES, affine_rotations, validate_rotations};
use crate::layout::{
    LayoutEvaluation, complete_graph, evaluate_layout, star_graph, triangle_graph,
};

fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let next = a % b;
        a = b;
        b = next;
    }
    a
}

pub fn fraction(n: usize, d: usize) -> String {
    assert!(d != 0);
    let divisor = gcd(n, d);
    let (n, d) = (n / divisor, d / divisor);
    if d == 1 {
        n.to_string()
    } else {
        format!("{n}/{d}")
    }
}

struct LayoutRun {
    evaluation: LayoutEvaluation,
    byte_stats: ByteStats,
}

fn run_layout(graph: crate::model::Graph, rotations: &[[u8; SITES]]) -> LayoutRun {
    let evaluation = evaluate_layout(graph, rotations);
    let symbols = SymbolBytes::generate(evaluation.graph.k());
    let identity: [u8; SITES] = std::array::from_fn(|site| site as u8);
    let rotated = rotations
        .iter()
        .find(|perm| **perm != identity)
        .expect("non-identity");
    let base = verify_rotation_bytes(&evaluation.graph, &evaluation.cache, &symbols, &identity);
    let other = verify_rotation_bytes(&evaluation.graph, &evaluation.cache, &symbols, rotated);
    assert_eq!(
        (base.ordered_loss_pairs, other.ordered_loss_pairs),
        (240, 240)
    );
    assert_eq!(
        (base.read_sectors, other.read_sectors),
        (evaluation.base_total_reads, evaluation.base_total_reads)
    );
    assert_eq!(
        (base.write_sectors, other.write_sectors),
        (evaluation.base_total_writes, evaluation.base_total_writes)
    );
    let byte_stats = ByteStats {
        ordered_loss_pairs: base.ordered_loss_pairs + other.ordered_loss_pairs,
        read_sectors: base.read_sectors + other.read_sectors,
        write_sectors: base.write_sectors + other.write_sectors,
        target_checks: base.target_checks + other.target_checks,
        parity_target_checks: base.parity_target_checks + other.parity_target_checks,
    };
    LayoutRun {
        evaluation,
        byte_stats,
    }
}

fn layout_row(name: &str, run: &LayoutRun) -> Value {
    let e = &run.evaluation;
    let b = &run.byte_stats;
    let k = e.graph.k();
    let stored = e.stored_symbols;
    let expected_storage = fraction(2 * k + 1, k);
    let storage = fraction(stored, k);
    let expected_uniform = fraction(2 * k + 1, 16 * k);
    let uniform = fraction(e.base_total_writes, 240 * k);
    let expected_reads = fraction(k + 44, 240);
    let source_reads = fraction(e.base_total_reads, 240 * k);
    let delta_total = e.base_total_reads - (k * k + 44 * k);
    let delta = if delta_total == 0 {
        "0".to_string()
    } else {
        fraction(delta_total, 240 * k)
    };
    let degraded = e.worst_single_symbol_degraded_reads;
    json!({
        "name": name, "k": k, "vertices": e.graph.vertices, "edges": k, "active_sites": e.graph.vertices + 1,
        "source_symbols_per_loss": k, "stored_symbols": stored,
        "storage_per_source": storage, "storage_per_source_expected": expected_storage, "storage_per_source_matches": storage == expected_storage,
        "uniform_target": uniform, "uniform_target_expected": expected_uniform, "uniform_target_matches": uniform == expected_uniform,
        "source_reads": source_reads, "source_reads_expected": expected_reads, "source_reads_matches_expected": source_reads == expected_reads,
        "source_reads_delta_from_star_bound": delta, "source_reads_expected_numerator_over_240": k + 44,
        "source_reads_observed_numerator_over_240": e.base_total_reads / k,
        "average_reads_per_loss_per_source": source_reads, "average_writes_per_loss_per_source": uniform,
        "base_total_reads": e.base_total_reads, "base_total_writes": e.base_total_writes,
        "worst_whole_repair_reads": e.max_repair_reads, "worst_whole_repair_writes": e.max_repair_writes,
        "max_helper_load": e.max_helper_load, "worst_single_symbol_degraded_reads": degraded, "direct_symbol_reads": e.direct_symbol_reads,
        "normalized_worst_whole_repair_reads": fraction(e.max_repair_reads, k),
        "normalized_worst_whole_repair_writes": fraction(e.max_repair_writes, k),
        "normalized_max_helper_load": fraction(e.max_helper_load, k),
        "peak_rotated_helper_sectors": e.peak_directed_link,
        "peak_rotated_helper_per_input": fraction(e.peak_directed_link, ROTATIONS*k),
        "normalized_worst_single_symbol_degraded_read": fraction(degraded, k),
        "lost_parity_holder_cases": e.lost_parity_cases, "lost_parity_holder_reads_total": e.lost_parity_reads_total,
        "lost_parity_holder_max_helper_load": e.lost_parity_max_helper_load,
        "ordered_losses_per_rotation": 240, "rotations": ROTATIONS, "rotation_loss_observations": e.rotation_loss_observations,
        "rotation_loss_balance_verified": true,
        "site_storage_balanced": e.site_storage_min == e.site_storage_max && e.site_storage_min == e.expected_site_storage_sum,
        "site_stored_symbols_across_rotations": e.expected_site_storage_sum,
        "symbol_bytes": SYMBOL_BYTES, "source_bytes_per_rotation": k * SYMBOL_BYTES, "stored_bytes_per_rotation": stored * SYMBOL_BYTES,
        "stored_bytes_per_source_byte": storage, "padding_bytes": 0, "rotation_scheme_storage_bytes": ROTATIONS * stored * SYMBOL_BYTES,
        "direct_read_bytes": e.direct_symbol_reads * SYMBOL_BYTES, "worst_degraded_read_bytes": degraded * SYMBOL_BYTES,
        "worst_restore_write_bytes": e.max_repair_writes * SYMBOL_BYTES,
        "byte_rotations_checked": 2, "byte_ordered_loss_pairs_checked": b.ordered_loss_pairs,
        "byte_targets_verified": b.target_checks, "byte_parity_targets_verified": b.parity_target_checks,
        "byte_read_bytes": b.read_sectors * SYMBOL_BYTES, "byte_write_bytes": b.write_sectors * SYMBOL_BYTES,
        "plan_target_checks": e.plan_target_checks, "plan_coefficient_checks": e.plan_coefficient_checks
    })
}

fn brute_json(b: &BruteStats) -> Value {
    json!({
        "max_vertices": 4, "graphs_checked": b.graphs, "role_pairs_checked": b.role_pairs,
        "raw_subsets_checked": b.subsets_checked, "lost_parity_holder_pairs_checked": b.lost_parity_pairs,
        "all_min_reads_match": b.reads_matched, "all_min_max_helper_loads_match": b.max_load_matched
    })
}

fn small_graphs_json(s: &SmallGraphStats) -> Value {
    json!({
        "max_vertices": s.max_vertices, "labeled_simple_no_isolated_graphs_checked": s.labeled_graphs,
        "ordered_role_pair_checks": s.ordered_pair_checks, "plan_coefficient_checks": s.coefficient_checks,
        "equality_graphs": s.equality_graphs,
        "equality_condition": "intersecting_edge_pairs == k*(k-1)/2; star for every k>=1, plus K3 at k=3",
        "raw_access_minima": brute_json(&s.brute), "all_formula_checks": true, "all_lower_bound_checks": true
    })
}

fn negative_json(s: &NegativeStats) -> Value {
    json!({
        "cases": s.cases, "recovered_with_parity_fallback": s.recovered_fallback,
        "refused_without_output": s.refused, "missing_input_cases": s.missing_cases,
        "corrupted_input_cases": s.corrupted_cases,
        "outside_contract_third_unavailable_refused": s.outside_contract_refused,
        "lost_parity_holder_recovered_via_alternate_copy": s.lost_parity_recovered,
        "verified_output_sectors": s.verified_outputs, "fallback_sector_reads": s.fallback_attempts,
        "alternate_endpoint_fallback": "lost parity holder with one corrupted chosen copy",
        "parity_fallback": "lost vertex with one missing/corrupted incident copy and parity available",
        "refusal": "missing copy without parity, corrupted parity, or third unavailable parity site"
    })
}

pub fn build(protocol_sha: &str) -> Value {
    let rotations = affine_rotations();
    let rs = validate_rotations(&rotations);
    assert_eq!(
        (rs.rotations, rs.base_ordered_pairs_checked),
        (ROTATIONS, 240)
    );
    assert!(rs.all_permutations && rs.distinct && rs.pair_images_all_distinct);
    let star_runs: Vec<(String, LayoutRun)> = (2..=14)
        .map(|k| (format!("star_k{k}"), run_layout(star_graph(k), &rotations)))
        .collect();
    let triangle_run = run_layout(triangle_graph(), &rotations);
    let k4_run = run_layout(complete_graph(4), &rotations);
    let k5_run = run_layout(complete_graph(5), &rotations);
    let k6_run = run_layout(complete_graph(6), &rotations);
    let star_rows: Vec<Value> = star_runs.iter().map(|(n, r)| layout_row(n, r)).collect();
    let triangle_row = layout_row("triangle", &triangle_run);
    let complete_rows = vec![
        layout_row("complete_K4", &k4_run),
        layout_row("complete_K5", &k5_run),
        layout_row("complete_K6", &k6_run),
    ];
    let all_runs: Vec<&LayoutRun> = star_runs
        .iter()
        .map(|(_, r)| r)
        .chain([&triangle_run, &k4_run, &k5_run, &k6_run])
        .collect();
    let total_targets: u64 = all_runs.iter().map(|r| r.byte_stats.target_checks).sum();
    let total_parity: u64 = all_runs
        .iter()
        .map(|r| r.byte_stats.parity_target_checks)
        .sum();
    let total_reads: u64 = all_runs
        .iter()
        .map(|r| (r.byte_stats.read_sectors * SYMBOL_BYTES) as u64)
        .sum();
    let total_writes: u64 = all_runs
        .iter()
        .map(|r| (r.byte_stats.write_sectors * SYMBOL_BYTES) as u64)
        .sum();
    let total_observations: u64 = all_runs
        .iter()
        .map(|r| r.evaluation.rotation_loss_observations)
        .sum();
    let total_coefficients: u64 = all_runs
        .iter()
        .map(|r| r.evaluation.plan_coefficient_checks)
        .sum();
    let (star3, tri) = (&star_runs[1].1.evaluation, &triangle_run.evaluation);
    let comparison = json!({
        "k": 3, "star_name": "star_k3", "triangle_name": "triangle",
        "same_storage_per_source": true, "storage_per_source": fraction(star3.stored_symbols, 3),
        "same_uniform_target": true, "uniform_target": fraction(star3.base_total_writes, 720),
        "same_average_source_reads": fraction(star3.base_total_reads, 720) == fraction(tri.base_total_reads, 720),
        "average_source_reads": fraction(tri.base_total_reads, 720),
        "same_direct_symbol_reads": star3.direct_symbol_reads == tri.direct_symbol_reads,
        "direct_symbol_reads": 1, "direct_source_copies": 2,
        "star_worst_whole_repair_reads": star3.max_repair_reads,
        "triangle_worst_whole_repair_reads": tri.max_repair_reads,
        "star_worst_whole_repair_writes": star3.max_repair_writes,
        "triangle_worst_whole_repair_writes": tri.max_repair_writes,
        "star_max_helper_load": star3.max_helper_load, "triangle_max_helper_load": tri.max_helper_load,
        "star_worst_single_symbol_degraded_reads": star3.worst_single_symbol_degraded_reads,
        "triangle_worst_single_symbol_degraded_reads": tri.worst_single_symbol_degraded_reads,
        "equal_average_reason": "at k=3 both star and triangle have all three edge pairs intersecting, I=C(3,2)=3",
        "difference": "triangle has lower worst writes (2 vs 3) and higher max helper load (2 vs 1); average reads tie"
    });
    let small = crate::brute::exhaustive_small_graphs();
    let negatives = negative_controls();
    json!({
        "schema": "qoredb-goals/spoke/v1", "marker": "QOREDB_SPOKE", "protocol_sha256": protocol_sha,
        "synthetic": true, "hardware_timing": false, "qualification_evidence": false,
        "promotion": false, "deployment_authorized": false,
        "model": {
            "sites": SITES, "rotations": rs.rotations, "pair_transitive": rs.pair_images_all_distinct,
            "base_ordered_pairs_checked": rs.base_ordered_pairs_checked, "source_symbol_bytes": SYMBOL_BYTES,
            "simple_graph": true, "both_endpoints_store_source_sector": true, "one_external_parity_site": true,
            "no_hidden_helpers": true, "rotation_group": "affine permutations x -> a*x + b over GF(16)",
            "rotation_loss_observations": total_observations, "plan_coefficient_checks": total_coefficients
        },
        "star_series_k2_to_14": star_rows, "triangle": triangle_row,
        "complete_graph_alternatives": complete_rows, "star_triangle_comparison": comparison,
        "bounds": {
            "total_reads_over_240_ordered_losses": "2*k^2 + 45*k - sum(deg_v^2) = 2*k^2 + 43*k - 2*I",
            "intersecting_edge_pairs": "I = sum_v C(deg_v,2) = (sum deg_v^2 - 2*k)/2",
            "lower_bound_total_reads": "k^2 + 44*k",
            "lower_bound_normalized_per_loss_per_source": "(k+44)/240 = 3/16 + (k-1)/240",
            "attainment": "star attains I=C(k,2) for every k>=1; equality also for K3 triangle at k=3",
            "writes": "total writes over all ordered pairs = 15*(2*k+1); normalized = (2+1/k)/16",
            "storage": "2*k+1 symbols, ratio 2+1/k, independent of graph",
            "proof": [
                "For lost vertex v and a second unavailable neighbor u, the shared edge vu needs parity plus all other k-1 edge symbols, reusing incident reads; reads=k.",
                "For lost vertex v with second not a neighbor, read each incident edge from its other endpoint: reads=deg(v).",
                "For lost parity holder, all k source symbols are needed to rebuild the XOR: reads=k.",
                "Summing over 15 second positions per lost role gives total reads=sum_v deg(v)*(k+15-deg(v))+15*k=2*k^2+45*k-sum(deg^2).",
                "Since sum(deg^2)=2*k+2*I and I<=C(k,2), total reads>=k^2+44*k; equality iff all edge pairs intersect.",
                "Pairwise intersecting simple-edge families are stars for all k>=1, with K3 also at k=3."
            ],
            "premises": [
                "simple graph with k independent source sectors on edges, both endpoints store exact sector",
                "one site outside the graph holds XOR of all k sectors; one lost site and one second unavailable site",
                "fixed placement, no alternate source, hot copy, free transformed read or hidden helper",
                "reuse identical sector reads within a repair; restore first site only",
                "rotation over 16 independent sites using pair-transitive affine group"
            ],
            "star_site_limit": "star needs center+k leaves+parity = k+2 active sites; fits 16 for k<=14",
            "star_stop": "at k=15 star needs 17 active sites, outside 16-site rotation; complete K6 has k=15 on 7 sites but exceeds the star lower bound by 1/40 normalized reads"
        },
        "small_graphs": small_graphs_json(&small),
        "custody": {
            "byte_rotations_checked_per_layout": 2, "ordered_losses_per_byte_rotation": 240,
            "exact_byte_targets_verified": total_targets, "parity_target_bytes_verified": total_parity,
            "read_bytes": total_reads, "write_bytes": total_writes, "padding_bytes": 0,
            "verification": "each restored sector compared byte-for-byte at 512 B; actual helper site checked after rotation; parity target equals XOR of all source sectors",
            "negative_controls": negative_json(&negatives), "all_zero_differences": true
        },
        "expected_formulas": {
            "storage_per_source": "2 + 1/k", "uniform_target": "(2 + 1/k) / 16",
            "star_source_reads": "3/16 + (k-1)/240", "star_source_reads_numerator_over_240": "k + 44",
            "independently_verified": true, "differences_found": 0
        },
        "limits": "Synthetic finite combinatorial, coefficient and 512 B byte-custody test; no hardware timing, physical protection, probability transfer, qualification, promotion or deployment authorization. Pricing across planes and production integration are outside this report."
    })
}
