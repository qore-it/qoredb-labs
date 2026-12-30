//! Spool integrated bounded file trial.
#[path = "spool/changes.rs"]
mod changes;
#[path = "shoal/codec.rs"]
mod codec;
#[path = "shoal/fixture.rs"]
mod data;
#[path = "spool/edges.rs"]
mod edges;
#[path = "anchors/fixture.rs"]
mod fixture;
#[path = "spool/format.rs"]
mod format;
#[path = "spool/gate.rs"]
mod gate;
#[path = "crossbar/history.rs"]
mod history;
#[path = "spool/lookup.rs"]
mod lookup;
#[path = "spool/ordinary.rs"]
mod ordinary;
#[path = "spool/owner.rs"]
mod owner;
#[path = "spool/recode.rs"]
mod recode;
#[path = "spool/route.rs"]
mod route;
#[path = "spool/store.rs"]
mod store;
#[path = "spool/support.rs"]
mod support;
#[path = "spool/validate.rs"]
mod validate;

use gate::Meter;
use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/spool-protocol.md");
const HEDDLE: &[u8] = include_bytes!("../../../docs/research/heddle-protocol.md");

#[test]
fn spool_file_trial() {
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
            codec::CAPSULE,
            codec::SECTOR,
            codec::FRONT
        ),
        (24, 512, 21, 104, 512, 8)
    );
    let row = rows[0];
    assert_eq!(codec::Capsule::decode(&row.encode()).unwrap(), row);
    assert_eq!(codec::intent_bytes(&row.intent_hex()).unwrap(), row.intent);
    let page = codec::Page::new(codec::shard(&row.name), vec![(row.name, row.position)]).unwrap();
    let page_raw = page.encode().unwrap();
    assert_eq!(
        codec::Page::decode(&page_raw).unwrap().find(&row.name),
        Some(row.position)
    );
    let tmp = tempfile::tempdir().unwrap();
    let (m_ordinary, ordinary) = ordinary::run(tmp.path(), &rows, &fixture, heads);
    let (m_edges, edges) = edges::run(tmp.path());
    let (m_recode, recode) = recode::run(tmp.path());
    let (m_changes, changes) = changes::run(tmp.path());
    let mut work = Meter::default();
    for meter in [&m_ordinary, &m_edges, &m_recode, &m_changes] {
        work.merge(meter);
    }
    let report = json!({
        "schema": "qoredb-reference/spool/v1",
        "protocol_sha256": sha256_hex(PLAN),
        "heddle_sha256": sha256_hex(HEDDLE),
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "fixed": {
            "b": 8,
            "d": 2,
            "tile_slots": 4,
            "scope_high_bits": 32,
            "suffix_bits": 96,
            "answer_bytes": 96,
            "narrow_tile_bytes": 72,
            "wide_tile_bytes": 80,
            "narrow_ordinal_bits": 48,
            "wide_ordinal_bits": 64,
            "max_owner_leaves": 64,
            "front": 8,
        },
        "ordinary": ordinary,
        "edges": edges,
        "recode": recode,
        "changes": changes,
        "work": work,
    });
    println!("\nQOREDB_SPOOL {}", serde_json::to_string(&report).unwrap());
}
