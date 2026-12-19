#[path = "../src/bin/topology-files/code.rs"]
pub mod code;
#[path = "../src/bin/topology-files/data.rs"]
pub mod data;
#[path = "../src/bin/topology-files/gf.rs"]
pub mod gf;

#[path = "upstream_repair/controls.rs"]
mod controls;
#[path = "upstream_repair/state.rs"]
mod state;
#[path = "upstream_repair/support.rs"]
mod support;

use code::Layout;
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::convergence::upstream::relay::{
    HELPERS, INPUT_PACKETS, NODES, PACKET_BYTES, PACKETS_PER_HELPER, RepairVersion, Route,
    TARGET_ROWS, run_route,
};

#[derive(Default)]
struct Summary {
    cases: usize,
    data_packets: usize,
    dest_packets: usize,
    data_bytes: usize,
    dest_bytes: usize,
    donor_packets: usize,
    donor_bytes: usize,
    max_helper_tx: usize,
    max_helper_rx: usize,
    combine_xor: usize,
    scratch_packets: usize,
    peak_scratch_packets: usize,
    scratch_bytes: usize,
    manifest_sha: usize,
    partial_sha: usize,
    sha_checks: usize,
    max_total_nonzero: usize,
    max_node_nonzero: usize,
    max_row_weight: usize,
}

fn route_index(route: Route) -> usize {
    match route {
        Route::Direct => 0,
        Route::OneCombiner => 1,
        Route::SplitTwo => 2,
    }
}

#[test]
fn all_losses_routes_and_rotations_match_direct_and_original() {
    assert_eq!(
        sha256_hex(support::TOPOLOGY_PLAN),
        support::TOPOLOGY_PLAN_SHA256
    );
    let data = data::canonical(Layout::Array8);
    let original_nodes = data.nodes.clone();
    let (manifest, _manifest_bytes) = support::anchored_manifest(&data);
    let mut summaries = [Summary::default(), Summary::default(), Summary::default()];
    let mut total_cases = 0usize;

    for lost in 0..NODES {
        for withheld in 0..NODES {
            if lost == withheld {
                continue;
            }
            let f = support::fixture(
                &data,
                &manifest,
                lost,
                withheld,
                RepairVersion::new(7, 1, 42),
            );
            let direct_d019 = support::direct_rows(&f, &data);
            let weights: Vec<usize> = f.d019.weights();
            let total_weights: usize = weights.iter().sum();
            let max_row_weight = weights.iter().copied().max().unwrap_or(0);
            let source_before = f.source.packets().to_vec();
            for route in [Route::Direct, Route::OneCombiner, Route::SplitTwo] {
                for rotation in 0..HELPERS {
                    let (verified, meter) =
                        run_route(&f.plan, &f.auth, &f.source, &f.operator, route, rotation)
                            .unwrap();
                    assert_eq!(verified.authorization, f.auth);
                    assert_eq!(verified.rows, direct_d019);
                    assert_eq!(verified.rows, data.nodes[lost]);
                    assert_eq!(meter.route, route);
                    assert_eq!(meter.rotation, rotation);

                    let (want_data, want_dest, want_partial_sha, want_xor, want_scratch) =
                        match route {
                            Route::Direct => (INPUT_PACKETS, INPUT_PACKETS, 0, 0, TARGET_ROWS),
                            Route::OneCombiner => (
                                (HELPERS - 1) * PACKETS_PER_HELPER + TARGET_ROWS,
                                TARGET_ROWS,
                                2,
                                0,
                                2 * TARGET_ROWS,
                            ),
                            Route::SplitTwo => (
                                (HELPERS - 2) * PACKETS_PER_HELPER + 2 * TARGET_ROWS,
                                2 * TARGET_ROWS,
                                4,
                                TARGET_ROWS,
                                3 * TARGET_ROWS,
                            ),
                        };
                    assert_eq!(
                        want_data,
                        match route {
                            Route::Direct => 48,
                            Route::OneCombiner => 56,
                            Route::SplitTwo => 64,
                        }
                    );
                    assert_eq!(meter.data_packets, want_data);
                    assert_eq!(meter.dest_packets, want_dest);
                    assert_eq!(meter.data_bytes, want_data * PACKET_BYTES);
                    assert_eq!(meter.dest_bytes, want_dest * PACKET_BYTES);
                    assert_eq!(meter.donor_packets, INPUT_PACKETS);
                    assert_eq!(meter.donor_bytes, INPUT_PACKETS * PACKET_BYTES);
                    for (node, &observed) in meter.donor_reads.iter().enumerate() {
                        let want = if f.helpers.contains(&node) {
                            PACKETS_PER_HELPER
                        } else {
                            0
                        };
                        assert_eq!(observed, want);
                    }
                    let (want_tx, want_rx) =
                        support::expected_tx_rx(route, rotation, &f.helpers, lost);
                    assert_eq!(meter.tx, want_tx);
                    assert_eq!(meter.rx, want_rx);
                    assert_eq!(meter.tx.iter().sum::<usize>(), meter.data_packets);
                    assert_eq!(meter.rx.iter().sum::<usize>(), meter.data_packets);
                    assert_eq!(meter.rx[lost], want_dest);
                    assert_eq!(meter.tx[withheld], 0);
                    assert_eq!(meter.rx[withheld], 0);

                    assert_eq!(meter.total_nonzero_ops, total_weights);
                    match route {
                        Route::Direct | Route::OneCombiner => {
                            assert_eq!(meter.max_node_nonzero_ops, total_weights);
                        }
                        Route::SplitTwo => {
                            let order = support::route_order(&f.helpers, rotation);
                            let group0 = support::subset_ops(&f.d019, &f.helpers, &order[..3]);
                            let group1 = support::subset_ops(&f.d019, &f.helpers, &order[3..]);
                            assert_eq!(group0 + group1, total_weights);
                            assert_eq!(meter.max_node_nonzero_ops, group0.max(group1));
                        }
                    }
                    assert_eq!(meter.combine_xor_packets, want_xor);
                    assert_eq!(meter.scratch_packets, want_scratch);
                    assert_eq!(meter.peak_scratch_packets, want_scratch);
                    assert_eq!(meter.scratch_bytes, want_scratch * PACKET_BYTES);
                    assert_eq!(meter.manifest_sha_checks, INPUT_PACKETS + TARGET_ROWS);
                    assert_eq!(meter.partial_sha_checks, want_partial_sha);
                    assert_eq!(
                        meter.sha_checks,
                        meter.manifest_sha_checks + want_partial_sha
                    );

                    let summary = &mut summaries[route_index(route)];
                    if summary.cases == 0 {
                        summary.data_packets = meter.data_packets;
                        summary.dest_packets = meter.dest_packets;
                        summary.data_bytes = meter.data_bytes;
                        summary.dest_bytes = meter.dest_bytes;
                        summary.donor_packets = meter.donor_packets;
                        summary.donor_bytes = meter.donor_bytes;
                        summary.combine_xor = meter.combine_xor_packets;
                        summary.scratch_packets = meter.scratch_packets;
                        summary.peak_scratch_packets = meter.peak_scratch_packets;
                        summary.scratch_bytes = meter.scratch_bytes;
                        summary.manifest_sha = meter.manifest_sha_checks;
                        summary.partial_sha = meter.partial_sha_checks;
                        summary.sha_checks = meter.sha_checks;
                    } else {
                        assert_eq!(summary.data_packets, meter.data_packets);
                        assert_eq!(summary.dest_packets, meter.dest_packets);
                        assert_eq!(summary.data_bytes, meter.data_bytes);
                        assert_eq!(summary.dest_bytes, meter.dest_bytes);
                        assert_eq!(summary.donor_packets, meter.donor_packets);
                        assert_eq!(summary.donor_bytes, meter.donor_bytes);
                        assert_eq!(summary.combine_xor, meter.combine_xor_packets);
                        assert_eq!(summary.scratch_packets, meter.scratch_packets);
                        assert_eq!(summary.peak_scratch_packets, meter.peak_scratch_packets);
                        assert_eq!(summary.scratch_bytes, meter.scratch_bytes);
                        assert_eq!(summary.manifest_sha, meter.manifest_sha_checks);
                        assert_eq!(summary.partial_sha, meter.partial_sha_checks);
                        assert_eq!(summary.sha_checks, meter.sha_checks);
                    }
                    summary.cases += 1;
                    let max_helper_tx = f
                        .helpers
                        .iter()
                        .map(|&helper| meter.tx[helper])
                        .max()
                        .unwrap_or(0);
                    let max_helper_rx = f
                        .helpers
                        .iter()
                        .map(|&helper| meter.rx[helper])
                        .max()
                        .unwrap_or(0);
                    summary.max_helper_tx = summary.max_helper_tx.max(max_helper_tx);
                    summary.max_helper_rx = summary.max_helper_rx.max(max_helper_rx);
                    summary.max_total_nonzero =
                        summary.max_total_nonzero.max(meter.total_nonzero_ops);
                    summary.max_node_nonzero =
                        summary.max_node_nonzero.max(meter.max_node_nonzero_ops);
                    summary.max_row_weight = summary.max_row_weight.max(max_row_weight);
                    total_cases += 1;
                }
            }
            assert_eq!(f.source.packets(), source_before.as_slice());
        }
    }

    assert_eq!(total_cases, 56 * 3 * HELPERS);
    assert_eq!(data.nodes, original_nodes);
    println!(
        "D064 upstream Array8 repair meter: 56 (lost,withheld) x 3 routes x 6 rotations = {total_cases} cases"
    );
    for (route, arm, summary) in [
        (Route::Direct, "before", &summaries[0]),
        (Route::OneCombiner, "after-one", &summaries[1]),
        (Route::SplitTwo, "after-two", &summaries[2]),
    ] {
        println!(
            "D064 arm={arm} route={} cases={} data_packets={} dest_packets={} data_bytes={} dest_bytes={} donor_packets={} donor_bytes={} max_helper_tx={} max_helper_rx={} combine_xor={} scratch_packets={} peak_scratch={} scratch_bytes={} manifest_sha={} partial_sha={} sha_checks={} nonzero_total_max={} max_nonzero_ops={} max_row_weight={}",
            route.name(),
            summary.cases,
            summary.data_packets,
            summary.dest_packets,
            summary.data_bytes,
            summary.dest_bytes,
            summary.donor_packets,
            summary.donor_bytes,
            summary.max_helper_tx,
            summary.max_helper_rx,
            summary.combine_xor,
            summary.scratch_packets,
            summary.peak_scratch_packets,
            summary.scratch_bytes,
            summary.manifest_sha,
            summary.partial_sha,
            summary.sha_checks,
            summary.max_total_nonzero,
            summary.max_node_nonzero,
            summary.max_row_weight,
        );
    }
}
