//! Tenon integrated bounded file trial.
#[path = "tenon/admission.rs"]
mod admission;
#[path = "tenon/checks.rs"]
mod checks;
#[path = "shoal/codec.rs"]
mod codec;
#[path = "shoal/fixture.rs"]
mod data;
#[path = "tenon/delta.rs"]
mod delta;
#[path = "tenon/derive.rs"]
mod derive;
#[path = "tenon/faults.rs"]
mod faults;
#[path = "anchors/fixture.rs"]
mod fixture;
#[path = "tenon/format.rs"]
mod format;
#[path = "tenon/gate.rs"]
mod gate;
#[path = "crossbar/history.rs"]
mod history;
#[path = "tenon/lookup.rs"]
mod lookup;
#[path = "tenon/pitch.rs"]
mod pitch;
#[path = "tenon/placement.rs"]
mod placement;
#[path = "tenon/reseal.rs"]
mod reseal;
#[path = "tenon/route.rs"]
mod route;
#[path = "tenon/store.rs"]
mod store;
#[path = "tenon/support.rs"]
mod support;

use gate::Meter;
use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/tenon-protocol.md");

#[test]
fn tenon_file_trial() {
    let mut h = history::build();
    let heads = (h.main.sequence, h.side.sequence);
    let fixture = data::build(&mut h);
    assert_eq!(heads, (32, 20));
    assert_eq!((h.main.sequence, h.side.sequence), heads);
    let rows = fixture.rows.clone();
    assert_eq!(rows.len(), 107);
    assert_eq!(
        (
            codec::ENTRY,
            codec::PAGE,
            codec::SLOTS,
            codec::SECTOR,
            codec::FRONT
        ),
        (24, 512, 21, 512, 8)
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
    let (m_ordinary, ordinary) = checks::ordinary(tmp.path(), &rows, &fixture, heads);
    let (m_edges, edges) = pitch::edges(tmp.path());
    let (m_faults, faults_value) = faults::run(tmp.path());
    let limit = admission::capacity(tmp.path());
    let mut work = Meter::default();
    for meter in [&m_ordinary, &m_edges, &m_faults] {
        work.merge(meter);
    }
    assert_eq!(work.pivot_write_bytes, work.pivot_readback_bytes);
    assert_eq!(work.residual_write_bytes, work.residual_readback_bytes);
    assert_eq!(work.tape_write_bytes, work.tape_readback_bytes);
    let report = json!({
        "schema": "qoredb-reference/tenon/v1",
        "protocol_sha256": sha256_hex(PLAN),
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "fixed": {
            "b": format::B,
            "d": format::D,
            "residual_slots": format::RES,
            "max_group": format::MAX_GROUP,
            "scope_bytes": 1,
            "prefix_high_bits": 32,
            "suffix_bits": 96,
            "answer_bytes": format::ANSWER,
            "pivot_file_bytes": format::PIVOT_BYTES,
            "residual_header_bytes": format::RES_HEADER,
            "residual_slot_bytes": format::SLOT_BYTES,
            "residual_file_max_bytes": format::RES_MAX,
            "front": format::FRONT,
            "max_leaves": format::MAX_LEAVES,
            "max_members": format::B * format::MAX_LEAVES,
            "ordinal_bits": 64,
            "file_range_cap": u64::MAX / format::ANSWER as u64,
        },
        "fixture": {
            "payload_bytes": fixture.payload_bytes,
            "nonwrites": fixture.nonwrites,
        },
        "ordinary": ordinary,
        "edges": edges,
        "faults": faults_value,
        "capacity":limit,
        "work": work,
    });
    println!("\nQOREDB_TENON {}", serde_json::to_string(&report).unwrap());
}
