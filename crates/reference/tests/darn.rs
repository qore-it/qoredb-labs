//! Matched Keel bank-write comparisons for the Darn protocol.
#![forbid(unsafe_code)]
#![recursion_limit = "512"]

#[path = "darn/compare.rs"]
mod compare;
#[path = "darn/reuse.rs"]
mod reuse;
#[path = "darn/support.rs"]
mod support;
#[path = "darn/trial.rs"]
mod trial;
#[path = "weft/support.rs"]
mod weft_support;

use qoredb_goals::canonical::sha256_hex;
use serde_json::{Map, Value, json};

const PLAN: &[u8] = include_bytes!("../../../docs/research/darn-protocol.md");

#[test]
fn darn_matched_growth_and_repeated_relocation_comparison() {
    let temp = tempfile::tempdir().unwrap();
    let mut trials = vec![];
    let mut reuses = vec![];
    for strategy in support::STRATEGIES {
        let name = strategy.name;
        trials.push(trial::run(
            &temp.path().join(format!("trial-{name}")),
            strategy,
        ));
        reuses.push(reuse::run(
            &temp.path().join(format!("reuse-{name}")),
            strategy,
        ));
    }

    let first_trial = &trials[0];
    for other in &trials[1..] {
        assert_eq!(
            other.logical, first_trial.logical,
            "normalized logical history"
        );
        assert_eq!(other.logical_sha256, first_trial.logical_sha256);
        assert_eq!(other.phases, first_trial.phases, "logical phases and syncs");
    }
    for i in 0..trials.len() {
        for j in i + 1..trials.len() {
            assert_ne!(trials[i].store_id, trials[j].store_id);
        }
    }
    let heights = first_trial.detail["heights"].clone();
    for (strategy, run) in support::STRATEGIES.iter().zip(&trials) {
        let detail = &run.detail;
        assert_eq!(
            detail["layout"],
            json!(support::layout_name(strategy.layout))
        );
        assert_eq!(
            detail["bank_write"],
            json!(support::method_name(strategy.method))
        );
        assert_eq!(detail["packs"], 257);
        assert_eq!(detail["positions"], 771);
        assert_eq!(detail["events"], 1028);
        assert_eq!(detail["heights"], heights);
        assert_eq!(detail["replayed"], 770);
        assert_eq!(detail["next_position"], 772);
        assert_eq!(
            run.logical["retries"],
            json!({"exact": 771, "changed": 771})
        );
        let decisions = run.logical["decisions"].as_array().unwrap();
        assert_eq!(decisions.len(), 771);
        for (i, decision) in decisions.iter().enumerate() {
            assert_eq!(decision["position"], json!(i as u64 + 1));
            assert_eq!(decision["outcome"]["sequence"], json!(i as u64 + 1));
        }
        assert_eq!(run.logical["next"]["position"], 772);
        for key in [
            "index_syncs",
            "index_dir_syncs",
            "control_syncs",
            "directory_syncs",
            "pack_syncs",
            "switches",
        ] {
            assert_eq!(
                detail["growth"][key], first_trial.detail["growth"][key],
                "growth {key} for {}",
                strategy.name
            );
            assert_eq!(
                detail["cold"][key], first_trial.detail["cold"][key],
                "cold {key} for {}",
                strategy.name
            );
            assert_eq!(
                detail["final_work"][key], first_trial.detail["final_work"][key],
                "final {key} for {}",
                strategy.name
            );
        }
        assert_eq!(detail["reconcile"]["reconciled"], json!(true));
        assert_eq!(detail["cold_reconcile"]["reconciled"], json!(true));
        assert_eq!(detail["final_reconcile"]["reconciled"], json!(true));
        assert_eq!(
            detail["growth"]["index_readback_bytes"],
            detail["growth"]["index_frame_bytes"]
        );
        assert_eq!(
            detail["final_work"]["index_readback_bytes"],
            detail["final_work"]["index_frame_bytes"]
        );
        let moves = detail["moves"].as_array().unwrap();
        assert_eq!(moves.len(), 4);
        for (move_, first_move) in moves
            .iter()
            .zip(first_trial.detail["moves"].as_array().unwrap())
        {
            assert_eq!(move_["reconcile"]["reconciled"], json!(true));
            assert_eq!(
                move_["reconcile"]["index_readback_bytes"],
                move_["reconcile"]["index_frame_bytes"]
            );
            assert_eq!(
                move_["work"]["index_writes"],
                first_move["work"]["index_writes"]
            );
            assert_eq!(
                move_["work"]["index_retired"],
                first_move["work"]["index_retired"]
            );
            assert_eq!(
                move_["work"]["index_syncs"],
                first_move["work"]["index_syncs"]
            );
        }
        assert_eq!(
            detail["verification"]["count"],
            first_trial.detail["verification"]["count"]
        );
        assert_eq!(detail["verification"]["verified"], json!(true));
    }

    let first_reuse = &reuses[0];
    for other in &reuses[1..] {
        assert_eq!(other.logical, first_reuse.logical, "reuse logical history");
        assert_eq!(other.logical_sha256, first_reuse.logical_sha256);
        assert_eq!(other.phases, first_reuse.phases, "reuse phases and syncs");
    }
    for (strategy, run) in support::STRATEGIES.iter().zip(&reuses) {
        let detail = &run.detail;
        assert_eq!(
            detail["layout"],
            json!(support::layout_name(strategy.layout))
        );
        assert_eq!(
            detail["bank_write"],
            json!(support::method_name(strategy.method))
        );
        assert_eq!(detail["packs"], 5);
        assert_eq!(detail["decisions"], 15);
        assert_eq!(detail["heights"], first_reuse.detail["heights"]);
        assert_eq!(detail["pack_positions"], json!([1, 13]));
        assert_eq!(detail["relocations_per_pack"], 40);
        assert_eq!(run.stable["pairs_stable"], json!(true));
        assert_eq!(run.stable["extent_growth"], json!(false));
        assert_eq!(run.stable["index_files_stable"], json!(true));
        assert_eq!(run.stable["reuses_stable"], json!(true));
        assert_eq!(run.stable["reuses_bounded_per_relocation"], json!(true));
        assert_eq!(run.stable["cold_and_warm"], json!(true));
        assert_eq!(run.stable["verified"], json!(true));
        assert_eq!(run.stable["scratch_files"], json!(0));
        for key in [
            "index_syncs",
            "index_dir_syncs",
            "control_syncs",
            "directory_syncs",
            "pack_syncs",
            "switches",
        ] {
            for field in [
                "population_work",
                "first_delta",
                "cold_open_work",
                "cold_work",
                "second_delta",
                "warm_work",
                "final_work",
            ] {
                assert_eq!(
                    detail[field][key], first_reuse.detail[field][key],
                    "reuse {field}.{key} for {}",
                    strategy.name
                );
            }
        }
        for field in [
            "population_reconcile",
            "first_reconcile",
            "cold_open_reconcile",
            "cold_reconcile",
            "second_reconcile",
            "warm_reconcile",
            "final_reconcile",
        ] {
            assert_eq!(
                detail[field]["reconciled"],
                json!(true),
                "reuse {field} for {}",
                strategy.name
            );
        }
        assert!(detail["cold_work"]["pack_reads"].as_u64().unwrap() > 0);
        assert!(detail["warm_work"]["pack_reads"].as_u64().unwrap() > 0);
        assert!(detail["cold_open_work"]["index_reads"].as_u64().unwrap() > 0);
    }

    let mut growth_traffic = Map::new();
    let mut fixed_population = Map::new();
    let mut fixed_first = Map::new();
    let mut fixed_second = Map::new();
    for ((strategy, trial_run), reuse_run) in support::STRATEGIES.iter().zip(&trials).zip(&reuses) {
        let name = strategy.name;
        let growth = compare::traffic(&trial_run.detail["growth"]);
        compare::assert_traffic(&growth, &format!("growth {name}"));
        growth_traffic.insert(name.to_owned(), growth);
        for (map, field, label) in [
            (&mut fixed_population, "population_work", "population"),
            (&mut fixed_first, "first_delta", "first"),
            (&mut fixed_second, "second_delta", "second"),
        ] {
            let traffic = compare::traffic(&reuse_run.detail[field]);
            compare::assert_traffic(&traffic, &format!("{label} {name}"));
            map.insert(name.to_owned(), traffic);
        }
    }
    let growth_traffic = Value::Object(growth_traffic);
    let fixed_population = Value::Object(fixed_population);
    let fixed_first = Value::Object(fixed_first);
    let fixed_second = Value::Object(fixed_second);

    let paired_whole_write =
        compare::metric(&growth_traffic["paired_whole"], &["index", "write_bytes"]);
    let paired_compare_write =
        compare::metric(&growth_traffic["paired_compare"], &["index", "write_bytes"]);
    let darn_whole_write =
        compare::metric(&growth_traffic["darn_whole"], &["index", "write_bytes"]);
    let darn_darn_write = compare::metric(&growth_traffic["darn_darn"], &["index", "write_bytes"]);
    let darn_compare_write =
        compare::metric(&growth_traffic["darn_compare"], &["index", "write_bytes"]);
    assert!(
        darn_darn_write < paired_whole_write,
        "Darn growth prediction failed: {darn_darn_write} >= paired baseline {paired_whole_write}"
    );
    assert!(
        darn_darn_write < darn_whole_write,
        "Darn growth prediction failed: {darn_darn_write} >= matched full control {darn_whole_write}"
    );
    assert!(
        paired_compare_write < paired_whole_write,
        "Paired Compare did not skip bytes: {paired_compare_write} >= {paired_whole_write}"
    );
    assert!(
        darn_compare_write < darn_whole_write,
        "Darn Compare did not skip bytes: {darn_compare_write} >= {darn_whole_write}"
    );
    for (whole_name, compare_name) in [
        ("paired_whole", "paired_compare"),
        ("darn_whole", "darn_compare"),
    ] {
        let whole = &growth_traffic[whole_name];
        let compared = &growth_traffic[compare_name];
        assert_eq!(compare::metric(whole, &["proof", "probe_reads"]), 0);
        assert!(compare::metric(compared, &["proof", "probe_reads"]) > 0);
        assert!(compare::metric(compared, &["proof", "probe_bytes"]) > 0);
        assert_eq!(
            compare::metric(whole, &["commands", "index_reads"]),
            compare::metric(compared, &["commands", "index_reads"]),
            "probe read must be separate from selected read count for {whole_name}"
        );
        assert_eq!(
            compare::metric(compared, &["proof", "probe_reads"]),
            compare::metric(compared, &["commands", "index_probe_reads"])
        );
        assert_eq!(
            compare::metric(compared, &["proof", "probe_bytes"]),
            compare::metric(compared, &["index", "probe_bytes"])
        );
        assert_eq!(whole["proof"]["reconciled"], json!(true));
        assert_eq!(compared["proof"]["reconciled"], json!(true));
    }
    assert_eq!(
        compare::metric(&growth_traffic["darn_whole"], &["proof", "probe_bytes"]),
        0
    );
    assert_eq!(
        compare::metric(&growth_traffic["darn_darn"], &["proof", "probe_bytes"]),
        0
    );

    let mut growth_ratios = Map::new();
    for strategy in support::STRATEGIES {
        growth_ratios.insert(
            strategy.name.to_owned(),
            compare::ratios(
                &growth_traffic["paired_whole"],
                &growth_traffic[strategy.name],
            ),
        );
    }
    let mut fixed_ratios = Map::new();
    for strategy in support::STRATEGIES {
        for (suffix, map) in [("first", &fixed_first), ("second", &fixed_second)] {
            fixed_ratios.insert(
                format!("{}_{}", strategy.name, suffix),
                compare::ratios(&map["paired_whole"], &map[strategy.name]),
            );
        }
    }
    let repeated_ratios = Value::Object(fixed_ratios);

    let detail = json!({
        "schema": "qoredb-reference/darn-detail/v1",
        "protocol_sha256": sha256_hex(PLAN),
        "growth": trials.iter().map(|run| run.detail.clone()).collect::<Vec<_>>(),
        "repeated": reuses.iter().map(|run| run.detail.clone()).collect::<Vec<_>>(),
        "comparison": {
            "traffic_formula": "index(reading + probe + write + readback) + control(read + write + readback) + payload(read + write + readback)",
            "weights": compare::weights(),
            "growth_traffic": growth_traffic,
            "growth_ratios_vs_paired_whole": growth_ratios,
            "fixed_population_traffic": {
                "population": fixed_population,
                "first": fixed_first,
                "second": fixed_second,
            },
            "fixed_population_ratios": repeated_ratios,
            "fixed_population_prediction_checked": true,
            "prediction": {
                "darn_darn_less_index_write_bytes_than_paired_whole": true,
                "darn_darn_less_index_write_bytes_than_darn_whole": true,
                "compare_skips_bytes_with_charged_probe": true,
            },
        },
        "timings": null,
    });
    println!("Darn detail: {}", serde_json::to_string(&detail).unwrap());

    let strategies: Vec<Value> = support::STRATEGIES
        .iter()
        .zip(&trials)
        .zip(&reuses)
        .map(|((strategy, trial_run), reuse_run)| {
            json!({
                "layout": support::layout_name(strategy.layout),
                "bank_write": support::method_name(strategy.method),
                "default_bank_write": support::method_name(support::default_method(strategy.layout)),
                "growth": trial_run.stable.clone(),
                "repeated": reuse_run.stable.clone(),
            })
        })
        .collect();
    let marker = json!({
        "schema": "qoredb-reference/darn/v1",
        "protocol_sha256": sha256_hex(PLAN),
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "strategies": strategies,
        "history": {
            "packs": 257,
            "decisions": 771,
            "committed": 771,
            "events": 1028,
            "heights": first_trial.detail["heights"],
            "replayed": first_trial.detail["replayed"],
            "pages": first_trial.detail["pages"],
            "old_cursor": first_trial.detail["old_cursor"],
            "resumed": first_trial.detail["resumed"],
            "next_position": first_trial.detail["next_position"],
            "retry_checks": {"exact": 771, "changed": 771},
            "verification": first_trial.detail["verification"],
            "logical_sha256": first_trial.logical_sha256,
        },
        "comparison": {
            "logical_outcomes_equal": true,
            "logical_work_equal": true,
            "heights_equal": true,
            "positions_equal": true,
            "syncs_equal": true,
            "proof_reconciled": true,
            "probe_charged_separately": true,
            "darn_less_index_write_bytes_than_paired_on_growth": true,
            "darn_less_index_write_bytes_than_matched_whole_on_growth": true,
            "compare_skips_bytes_and_probes": true,
            "distinct_store_ids": true,
            "repeated_fixed_population": {
                "positions": [1, 13],
                "relocations_per_pack": 40,
                "extent_growth": false,
                "pairs_stable": true,
                "index_files_stable": true,
                "reuses_stable": true,
                "cold_and_warm": true,
                "bounded_lookup": true,
                "scratch_free": true,
                "verified": true,
                "logical_sha256": first_reuse.logical_sha256,
            },
        },
    });
    println!("\nQOREDB_DARN {marker}");
}
