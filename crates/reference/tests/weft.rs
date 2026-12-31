//! Integration comparison of Keel's three index layouts on one history.
#![forbid(unsafe_code)]
#[path = "weft/reuse.rs"]
mod reuse;
#[path = "weft/support.rs"]
mod support;
#[path = "weft/trial.rs"]
mod trial;

use qoredb_goals::canonical::sha256_hex;
use qoredb_reference::next::IndexLayout;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/weft-protocol.md");

fn mode_name(mode: IndexLayout) -> &'static str {
    match mode {
        IndexLayout::Loose => "Loose",
        IndexLayout::Compact => "Compact",
        IndexLayout::Paired => "Paired",
        IndexLayout::Darn => unreachable!("not in the Weft panel"),
    }
}

#[test]
fn weft_index_layout_comparison() {
    let temp = tempfile::tempdir().unwrap();
    let modes = [
        IndexLayout::Loose,
        IndexLayout::Compact,
        IndexLayout::Paired,
    ];
    let mut trials = vec![];
    let mut reuses = vec![];
    for mode in modes {
        let name = mode_name(mode);
        trials.push(trial::run(
            &temp.path().join(format!("trial-{}", name.to_lowercase())),
            mode,
        ));
        reuses.push(reuse::run(
            &temp.path().join(format!("reuse-{}", name.to_lowercase())),
            mode,
        ));
    }

    let first = &trials[0];
    for other in &trials[1..] {
        assert_eq!(other.logical, first.logical);
        assert_eq!(other.logical_sha256, first.logical_sha256);
        assert_eq!(other.phases, first.phases);
        assert_ne!(other.store_id, first.store_id);
    }
    assert_ne!(trials[1].store_id, trials[2].store_id);

    let compact_syncs = trials[1].detail["growth"]["index_syncs"].as_u64().unwrap();
    let paired_syncs = trials[2].detail["growth"]["index_syncs"].as_u64().unwrap();
    let loose_syncs = trials[0].detail["growth"]["index_syncs"].as_u64().unwrap();
    assert!(
        paired_syncs < compact_syncs,
        "paired index syncs {paired_syncs} not fewer than compact {compact_syncs}"
    );

    for (mode, reuse) in modes.into_iter().zip(&reuses) {
        assert_eq!(reuse.stable["extent_growth"], json!(false));
        assert_eq!(reuse.stable["scratch_files"], json!(0));
        assert_eq!(reuse.stable["bounded_lookup"], json!(true));
        assert_eq!(reuse.stable["verified"], json!(true));
        assert_eq!(
            reuse.stable["index_bin_files_before"],
            reuse.stable["index_bin_files_after"]
        );
        assert_eq!(reuse.stable["pairs_before"], reuse.stable["pairs_after"]);
        let first_reuses = reuse.stable["reuses_first"].as_u64().unwrap();
        let second_reuses = reuse.stable["reuses_second"].as_u64().unwrap();
        if mode == IndexLayout::Paired {
            assert!(first_reuses >= 32);
            assert!(second_reuses >= 32);
        } else {
            assert_eq!((first_reuses, second_reuses), (0, 0));
        }
    }

    let comparison = json!({
        "logical_outcomes_equal": true,
        "logical_work_equal": true,
        "distinct_store_ids": true,
        "paired_fewer_index_syncs_than_compact": true,
        "loose_index_syncs": loose_syncs,
        "compact_index_syncs": compact_syncs,
        "paired_index_syncs": paired_syncs,
        "repeated_fixed_population": {
            "extent_growth": false,
            "scratch_files": false,
            "bounded_lookup": true,
            "position_independent": true,
            "verified": true,
        },
    });

    let detail = json!({
        "layouts": trials.iter().map(|run| run.detail.clone()).collect::<Vec<_>>(),
        "reuse": reuses.iter().map(|run| run.detail.clone()).collect::<Vec<_>>(),
        "comparison": comparison.clone(),
    });
    println!("Weft detail: {}", serde_json::to_string(&detail).unwrap());

    let marker = json!({
        "schema": "qoredb-reference/weft/v1",
        "protocol_sha256": sha256_hex(PLAN),
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "layouts": trials.iter().map(|run| run.stable.clone()).collect::<Vec<_>>(),
        "reuse": reuses.iter().map(|run| run.stable.clone()).collect::<Vec<_>>(),
        "comparison": comparison,
    });
    println!("\nQOREDB_WEFT {marker}");
}
