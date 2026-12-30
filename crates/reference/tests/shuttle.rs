//! Shuttle integrated bounded file trial.
#[path = "shuttle/attacks.rs"]
mod attacks;
#[path = "shuttle/checks.rs"]
mod checks;
#[path = "shoal/codec.rs"]
mod codec;
#[path = "shoal/fixture.rs"]
mod data;
#[path = "shuttle/edges.rs"]
mod edges;
#[path = "shuttle/files.rs"]
mod files;
#[path = "anchors/fixture.rs"]
mod fixture;
#[path = "shuttle/format.rs"]
mod format;
#[path = "shuttle/gate.rs"]
mod gate;
#[path = "crossbar/history.rs"]
mod history;
#[path = "shuttle/interval.rs"]
mod interval;
#[path = "shuttle/journal.rs"]
mod journal;
#[path = "shuttle/lookup.rs"]
mod lookup;
#[path = "shuttle/route.rs"]
mod route;
#[path = "shuttle/scenarios.rs"]
mod scenarios;
#[path = "shuttle/update.rs"]
mod update;

use files::Meter;
use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/shuttle-protocol.md");

#[test]
fn shuttle_file_trial() {
    let mut h = history::build();
    let heads = (h.main.sequence, h.side.sequence);
    let fixture = data::build(&mut h);
    assert_eq!(heads, (32, 20));
    assert_eq!((h.main.sequence, h.side.sequence), heads);
    let rows = fixture.rows.clone();
    assert_eq!(codec::SECTOR, 512);
    assert_eq!(codec::FRONT, format::FRONT);
    for c in &rows {
        assert_eq!(codec::Capsule::decode(&c.encode()).unwrap(), *c);
        assert_eq!(codec::intent_bytes(&c.intent_hex()).unwrap(), c.intent);
        let p = codec::Page::new(codec::shard(&c.name), vec![(c.name, c.position)]).unwrap();
        assert_eq!(
            codec::Page::decode(&p.encode().unwrap())
                .unwrap()
                .find(&c.name),
            Some(c.position)
        );
    }
    let tmp = tempfile::tempdir().unwrap();
    let (m_ordinary, ordinary) = checks::ordinary(tmp.path(), &rows, &fixture, heads);
    let (m_forced, forced) = checks::forced(tmp.path());
    let (m_perm, permissions) = scenarios::permissions(tmp.path());
    let (m_admit, admission) = scenarios::admission(tmp.path());
    let (m_recover, recovery) = scenarios::recovery(tmp.path());
    let (m_corrupt, corruption) = scenarios::corruption(tmp.path());
    let (m_attack, attack) = attacks::run(tmp.path());
    let edge_cases = edges::check(tmp.path());
    let mut work = Meter::default();
    for meter in [
        &m_ordinary,
        &m_forced,
        &m_perm,
        &m_admit,
        &m_recover,
        &m_corrupt,
        &m_attack,
    ] {
        work.merge(meter);
    }
    assert_eq!(work.changed_cells, work.data_writes);
    assert_eq!(work.data_writes, work.proof_writes);
    assert_eq!(work.data_write_bytes, work.data_readback_bytes);
    assert_eq!(work.proof_write_bytes, work.proof_readback_bytes);
    assert_eq!(work.validation_tape_reads, 0);
    let report = json!({
        "schema": "qoredb-reference/shuttle/v1",
        "protocol_sha256": sha256_hex(PLAN),
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "fixed": {
            "b": 8,
            "d": 2,
            "name_bytes": 16,
            "ordinal_bytes": 8,
            "answer_bytes": 96,
            "front": 8,
            "max_leaves": 64,
            "max_positions": 1024,
            "max_changes": 16,
            "root_selector_bytes_cap": 8192,
        },
        "ordinary_work":m_ordinary,
        "edge_cases":edge_cases,
        "ordinary": ordinary,
        "forced": forced,
        "permissions": permissions,
        "admission": admission,
        "recovery": recovery,
        "corruption": corruption,
        "attacks": attack,
        "work": work,
    });
    println!(
        "\nQOREDB_SHUTTLE {}",
        serde_json::to_string(&report).unwrap()
    );
}
