//! Rivet integrated file trial.
#[path = "rivet/audit.rs"]
mod audit;
#[path = "rivet/challenge.rs"]
mod challenge;
#[path = "rivet/checks.rs"]
mod checks;
#[path = "shoal/codec.rs"]
mod codec;
#[path = "rivet/collision.rs"]
mod collision;
#[path = "shoal/fixture.rs"]
mod data;
#[path = "rivet/delta.rs"]
mod delta;
#[path = "anchors/fixture.rs"]
mod fixture;
#[path = "rivet/format.rs"]
mod format;
#[path = "rivet/gate.rs"]
mod gate;
#[path = "rivet/graphs.rs"]
mod graphs;
#[path = "crossbar/history.rs"]
mod history;
#[path = "rivet/lookup.rs"]
mod lookup;
#[path = "rivet/placement.rs"]
mod placement;
#[path = "rivet/plan.rs"]
mod plan;
#[path = "rivet/selector.rs"]
mod selector;
#[path = "rivet/store.rs"]
mod store;
#[path = "rivet/trial.rs"]
mod trial;
#[path = "rivet/verify.rs"]
mod verify;

use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/rivet-protocol.md");

#[test]
fn rivet_file_trial() {
    let mut h = history::build();
    let fixture = data::build(&mut h);
    let ordered = fixture.rows;
    let heads = (h.main.sequence, h.side.sequence);
    let tmp = tempfile::tempdir().unwrap();
    let (trial, checks) = checks::ordinary(tmp.path(), &ordered, heads).unwrap();
    let collision = collision::run(&tmp.path().join("collision")).unwrap();
    let hazards = challenge::run(&tmp.path().join("staged")).unwrap();
    let controls = challenge::matched(tmp.path(), &ordered).unwrap();
    let graphs = graphs::check(tmp.path()).unwrap();
    let root_bytes = trial.root.encode().unwrap().len() as u64;
    let report = json!({
        "schema": "qoredb-reference/rivet/v1",
        "protocol_sha256": sha256_hex(PLAN),
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "payload": fixture.payload_bytes,
        "capsules": ordered.len(),
        "nonwrites": fixture.nonwrites,
        "shared_main_side_ids": fixture.shared_ids,
        "exact_retries": fixture.exact_retries,
        "changed_intents_refused": fixture.changed_refused,
        "heads": {"main": heads.0, "side": heads.1},
        "front_capacity": format::FRONT,
        "page_cap": trial.root.page_cap,
        "augment_budget": trial.root.augment_budget,
        "membership_bytes": format::PAGE,
        "membership_slots": format::SLOTS,
        "answer_bytes": format::ANSWER_BYTES,
        "tape_bytes": format::TAPE_BYTES,
        "correction_slots": format::CORRECTION_SLOTS,
        "root_bytes": root_bytes,
        "checks": checks,
        "work": trial.meter,
        "collision": collision,
        "staged": hazards,
        "matched":controls,
        "graphs":graphs,
    });
    println!("\nQOREDB_RIVET {}", serde_json::to_string(&report).unwrap());
}
