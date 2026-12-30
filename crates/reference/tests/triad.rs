//! File-backed retention and replacement experiment. Not an election.
#[path = "crossbar/bank.rs"]
mod bank;
#[path = "triad/cold.rs"]
mod cold;
#[path = "anchors/fixture.rs"]
mod fixture;
#[path = "crossbar/history.rs"]
mod history;
#[path = "triad/index.rs"]
mod index;
#[path = "triad/negatives.rs"]
mod negatives;
#[path = "freeze_home/oracle.rs"]
mod oracle;
#[path = "triad/read.rs"]
mod read;
#[path = "triad/scenario.rs"]
mod scenario;
#[path = "triad/tape.rs"]
mod tape;

use qoredb_goals::canonical::sha256_hex;
use read::{Charges, Gate, Home, Query};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

const PLAN: &[u8] = include_bytes!("../../../docs/research/triad-protocol.md");

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
enum Address {
    Version(bool, String, u64),
    Receipt(bool, String),
}

type Entry = bank::Pointer;

#[derive(Default, Serialize, Debug, Eq, PartialEq)]
struct Checked {
    points: usize,
    inherited: usize,
    deletes: usize,
    restores: usize,
    receipts: usize,
    retry_present: usize,
    nonwrites: usize,
    ranges: usize,
    empty: usize,
}

fn queries(oracle: &oracle::Oracle, home: &Home, gate: &Gate) -> (Checked, Charges) {
    let mut checked = Checked::default();
    let mut work = Charges::default();
    let mut ranges = BTreeMap::new();
    for (side, at, key, expected) in &oracle.points {
        let q = Query {
            side: *side,
            at: *at,
            key: key.clone(),
        };
        let got = home.point(gate, &q, &mut work).unwrap();
        assert_eq!(&got, expected, "{q:?}");
        checked.points += 1;
        if let Some(v) = got {
            checked.inherited += usize::from(*side && v.origin == "main");
            checked.restores += usize::from(matches!(
                v.version.operation,
                qoredb::Operation::Restore { .. }
            ));
            if v.version.operation.is_deleted() {
                checked.deletes += 1;
            } else {
                ranges
                    .entry((*side, *at))
                    .or_insert_with(BTreeMap::new)
                    .insert(key, v);
            }
        }
    }
    // Complete fixture universe only. No indexed range performance claim.
    for (side, at, expected) in &oracle.ranges {
        let map = ranges.remove(&(*side, *at)).unwrap_or_default();
        assert!(map.values().eq(expected.iter()));
        for (lo, hi) in [("r0", "r9"), ("r2/0010", "r2/0022"), ("z", "zz")] {
            let any = map.keys().any(|k| (lo..hi).contains(&k.as_str()));
            assert_eq!(
                any,
                expected
                    .iter()
                    .any(|v| (lo..hi).contains(&v.version.entity.as_str()))
            );
            checked.ranges += 1;
            checked.empty += usize::from(!any);
        }
    }
    assert!(ranges.is_empty());
    let fetched = work.hot.packets + work.cold.packets;
    for (side, id, want) in &oracle.outcomes {
        let got = home.receipt(gate, *side, id, &mut work).unwrap();
        assert_eq!(&got, want);
        checked.receipts += 1;
        if let Some(d) = got {
            let other = oracle
                .changed
                .iter()
                .find(|(s, k, _)| s == side && k == id)
                .unwrap();
            assert_ne!(d.intent, other.2);
            checked.retry_present += 1;
            checked.nonwrites += usize::from(d.outcome.sequence.is_none());
        }
    }
    assert_eq!(fetched, work.hot.packets + work.cold.packets);
    assert_eq!(checked.points, work.misses + work.hits);
    assert_eq!(
        (checked.receipts, checked.retry_present, checked.nonwrites),
        (74, 52, 8)
    );
    assert!(
        checked.inherited > 0 && checked.deletes > 0 && checked.restores > 0 && checked.empty > 0
    );
    assert_eq!(
        work.directory.file_bytes + 4 * work.directory.loads,
        work.directory.bytes
    );
    (checked, work)
}

#[test]
fn detached_history_survives_joint_loss() {
    let h = history::build();
    let oracle = oracle::collect(&h);
    let mut runs = vec![];
    for zone in 0..4 {
        runs.push(scenario::trial(&h, &oracle, zone));
    }
    println!(
        "\nQOREDB_TRIAD_FILES {}",
        json!({
            "schema":"qoredb-reference/triad-files/v1","protocol_sha256":sha256_hex(PLAN),
            "floor_protocol_sha256":sha256_hex(include_bytes!("../../../docs/research/triad-floor-protocol.md")),
            "synthetic":true,"hardware_timing":false,"promotion":false,
            "qualification_evidence":false,"deployment_authorized":false,
            "logical_bytes":fixture::plaintext_logical_bytes(&h),
            "directory_format":bank::floors(Address::Receipt(false,String::new())),
            "runs":runs
        })
    );
}
