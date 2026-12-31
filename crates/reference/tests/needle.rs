//! Needle bounded file trial: one diverse pack per arena batch from proven misses.
#[path = "needle/capacity.rs"]
mod capacity;
#[path = "needle/checks.rs"]
mod checks;
#[path = "needle/controls.rs"]
mod controls;
#[path = "needle/derive.rs"]
mod derive;
#[path = "needle/faults.rs"]
mod faults;
#[path = "needle/fold.rs"]
mod fold;
#[path = "needle/folds.rs"]
mod folds;
#[path = "needle/format.rs"]
mod format;
#[path = "needle/gate.rs"]
mod gate;
#[path = "needle/interrupt.rs"]
mod interrupt;
#[path = "needle/lookup.rs"]
mod lookup;
#[path = "needle/multihop.rs"]
mod multihop;
#[path = "needle/recovery.rs"]
mod recovery;
#[path = "needle/reseal.rs"]
mod reseal;
#[path = "needle/route.rs"]
mod route;
#[path = "needle/store.rs"]
mod store;
#[path = "needle/support.rs"]
mod support;
#[path = "needle/tamper.rs"]
mod tamper;
#[path = "needle/twine.rs"]
mod twine;
#[path = "needle/validate.rs"]
mod validate;

#[path = "shoal/codec.rs"]
mod codec;
#[path = "shoal/fixture.rs"]
mod data;
#[path = "anchors/fixture.rs"]
mod fixture;
#[path = "crossbar/history.rs"]
mod history;
#[path = "tenon/answer.rs"]
mod tenon_format;

use gate::Meter;
use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/needle-protocol.md");

#[test]
fn needle_file_trial() {
    let mut h = history::build();
    let heads = (h.main.sequence, h.side.sequence);
    let fixture = data::build(&mut h);
    assert_eq!(heads, (32, 20));
    let rows = fixture.rows.clone();
    assert_eq!(rows.len(), 107);
    assert_eq!(
        (
            codec::ENTRY,
            codec::PAGE,
            codec::SLOTS,
            codec::CAPSULE,
            codec::SECTOR,
            codec::FRONT
        ),
        (24, 512, 21, 104, 512, 8)
    );
    let first = rows[0];
    let page = codec::Page::new(
        codec::shard(&first.name),
        vec![(first.name, first.position)],
    )
    .unwrap();
    assert_eq!(
        codec::Page::decode(&page.encode().unwrap())
            .unwrap()
            .find(&first.name),
        Some(first.position)
    );
    for row in &rows {
        assert_eq!(codec::Capsule::decode(&row.encode()).unwrap(), *row);
        assert_eq!(codec::intent_bytes(&row.intent_hex()).unwrap(), row.intent);
    }
    let tmp = tempfile::tempdir().unwrap();
    let (m_ordinary, oracle_ordinary, m_cold, ordinary) =
        checks::ordinary(tmp.path(), &rows, &fixture, heads);
    let (m_controls, oracle_controls, controls_value) = controls::run(tmp.path());
    let (m_faults, oracle_faults, faults_value) = faults::run(tmp.path());
    let (m_folds, oracle_folds, folds_value) = folds::run(tmp.path());
    let (m_multihop, oracle_multihop, multihop_value) = multihop::run(tmp.path());
    let capacity = capacity::run(tmp.path());

    let geometry = twine::geometry_checks();
    let hard_inputs = twine::hard_checks();
    let needle_geometry = geometry
        .iter()
        .find(|g| g.high_bits == 24 && g.ordinal_bytes == 8)
        .unwrap();
    assert_eq!(needle_geometry.slots, format::SLOTS);
    assert_eq!(needle_geometry.slot_block_bytes, 504);

    let mut work = Meter::default();
    for meter in [
        &m_ordinary,
        &m_controls,
        &m_faults,
        &m_folds,
        &m_multihop,
        &m_cold,
    ] {
        work.merge(meter);
    }
    let mut oracle = Meter::default();
    for meter in [
        &oracle_ordinary,
        &oracle_controls,
        &oracle_faults,
        &oracle_folds,
        &oracle_multihop,
    ] {
        oracle.merge(meter);
    }
    assert_eq!(work.route_write_bytes, work.route_readback_bytes);
    assert_eq!(work.rule_write_bytes, work.rule_readback_bytes);
    assert_eq!(work.page_write_bytes, work.page_readback_bytes);
    assert_eq!(work.tape_write_bytes, work.tape_readback_bytes);

    let report = json!({
        "schema": "qoredb-reference/needle/v1",
        "protocol_sha256": sha256_hex(PLAN),
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "fixed": {
            "arena_high_bits": format::HIGH_BYTES * 8,
            "high_bytes": format::HIGH_BYTES,
            "suffix_bytes": format::SUFFIX_BYTES,
            "suffix_bits": format::SUFFIX_BYTES * 8,
            "position_bits": format::POSITION_BYTES * 8,
            "slot_bytes": format::SLOT_BYTES,
            "slot_block_bytes": format::SLOTS * format::SLOT_BYTES,
            "header_bytes": format::HEADER,
            "page_bytes": format::PAGE_BYTES,
            "slots_per_page": format::SLOTS,
            "answer_bytes": format::ANSWER,
            "answer_seal_bytes": format::SEAL,
            "rule_header_bytes": format::RULE_HEADER,
            "rule_record_bytes": format::RULE_BYTES,
            "max_batch": format::MAX_BATCH,
            "max_rules_per_arena": format::MAX_RULES,
            "max_pages_per_arena": format::MAX_PAGES,
            "max_base_pages_per_arena": format::MAX_BASE_PAGES,
            "max_arenas": format::MAX_ARENAS,
            "max_total_pages": format::MAX_TOTAL_PAGES,
            "max_total_rules": format::MAX_TOTAL_RULES,
            "modulus": format::MODULUS,
            "coordinate_alphabet": format::MODULUS,
            "coordinate_bits": 9,
            "value_bits": 9,
            "predicate_bits": 17,
            "max_coefficient": 336 * 337 + 336,
            "file_range_cap": u64::MAX / format::ANSWER as u64,
        },
        "fixture": {
            "rows": rows.len(),
            "payload_bytes": fixture.payload_bytes,
            "nonwrites": fixture.nonwrites,
            "shared_main_side_ids": fixture.shared_ids,
            "exact_retries": fixture.exact_retries,
            "changed_refused": fixture.changed_refused,
            "heads": {"main": heads.0, "side": heads.1},
            "capsule_bytes": codec::CAPSULE,
            "scopes": 2,
        },
        "twine": {
            "modulus": format::MODULUS,
            "coordinate_alphabet": format::MODULUS,
            "max_coordinate": format::MODULUS - 1,
            "suffix_bytes": format::SUFFIX_BYTES,
            "degree": format::SUFFIX_BYTES - 1,
            "slots": format::SLOTS,
            "max_occupant_roots": format::SLOTS * (format::SUFFIX_BYTES - 1),
            "slack_coordinates": format::MODULUS as usize
                - format::SLOTS * (format::SUFFIX_BYTES - 1),
            "alphabet_bytes": 256,
            "hard_inputs": hard_inputs,
            "geometry": geometry,
            "ordinary_failed_coordinates": ordinary["ordinary_work"]["failed_coordinates"],
            "ordinary_logical_rules": ordinary["ordinary_work"]["logical_rules"],
            "ordinary_predicate_evals": ordinary["ordinary_work"]["predicate_evals"],
            "ordinary_max_coordinate": ordinary["ordinary_work"]["max_coordinate"],
            "ordinary_max_failed": ordinary["ordinary_work"]["max_failed_coordinate"],
        },
        "ordinary": ordinary,
        "controls": controls_value,
        "faults": faults_value,
        "folds": folds_value,
        "multihop": multihop_value,
        "capacity":capacity,
        "checks": {
            "protocol_cases": true,
            "stale_miss_refused_at_52": true,
            "diverted_member_refused": true,
            "resealed_omission_position_edge_refused": true,
            "interruption_recovery_both_sides": true,
            "withheld_other_arena_isolated": true,
            "equal_suffix_scopes": true,
            "multi_hop_lookup": true,
            "false_edges_negative": true,
            "shared_page_control": true,
            "dense_control": true,
            "ninth_refused": true,
            "cold_refill_verified": true,
            "write_readback_equal": true,
            "twine_geometry_cases": geometry.len(),
            "twine_hard_inputs": hard_inputs,
            "ordinary_rows": ordinary["rows"],
            "fault_rows": faults_value["rows_verified"],
            "fold_rows": folds_value["repeated_folds"]["rows_verified"],
            "multihop_rows": multihop_value["rows_verified"],
        },
        "work": work,
        "oracle": oracle,
    });
    println!(
        "\nQOREDB_NEEDLE {}",
        serde_json::to_string(&report).unwrap()
    );
}
