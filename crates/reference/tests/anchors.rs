//! Drop the constructor, lose one site and serve from selected voter files.
#[path = "anchors/access.rs"]
mod access;
#[path = "anchors/disk.rs"]
mod disk;
#[path = "anchors/faults.rs"]
mod faults;
#[path = "anchors/fixture.rs"]
mod fixture;
#[path = "crossbar/history.rs"]
mod history;
#[path = "anchors/page.rs"]
mod page;
#[path = "anchors/restart.rs"]
mod restart;

use access::{Mount, Updates, Writer};
use disk::Reads;
use fixture::{Decision, intent, slot};
use history::{FORK, History};
use qoredb::{BranchCut, BranchVersion, Selector, TransactionStatus};
use qoredb_goals::canonical::sha256_hex;
use serde::Serialize;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

const PLAN: &[u8] = include_bytes!("../../../docs/research/anchor-rank-protocol.md");
const PAIRS: [[usize; 2]; 3] = [[0, 1], [1, 2], [0, 2]];

#[derive(Default, Serialize)]
struct Checks {
    seal_reads: usize,
    points: usize,
    absent: usize,
    inherited: usize,
    tombstones: usize,
    receipts: usize,
    missing_ids: usize,
    nonwrites: usize,
    changed_intent: usize,
    ranges: usize,
    empty: usize,
    cells: usize,
    descriptors: usize,
    body_probes: usize,
    body_bytes: usize,
    largest_point_probes: usize,
    largest_range_probes: usize,
}

impl Checks {
    fn add(&mut self, w: &Reads) {
        self.seal_reads += w.seals;
        self.cells += w.cells;
        self.descriptors += w.descriptors;
        self.body_probes += w.probes;
        self.body_bytes += w.bytes;
    }
}

fn version(raw: &str) -> BranchVersion {
    serde_json::from_str(raw).unwrap()
}

fn latest(m: &Mount<'_>, cut: &BranchCut, key: &str, w: &mut Reads) -> Option<BranchVersion> {
    let mut through = cut.sequence;
    if cut.branch == "side" && through > FORK {
        let own = m.read(slot(true, false, key), through, w).unwrap();
        if let Some(row) = own.get(key) {
            return Some(version(row));
        }
        through = FORK;
    }
    let parent = m.read(slot(false, false, key), through, w).unwrap();
    parent.get(key).map(|v| version(v))
}

// This deliberately pays for every bucket. Owner hashing alone does
// not supply an ordered range index.
fn visible(m: &Mount<'_>, cut: &BranchCut, w: &mut Reads) -> BTreeMap<String, BranchVersion> {
    let mut rows = BTreeMap::new();
    let side = cut.branch == "side";
    for (start, through) in [
        (
            0,
            if side {
                cut.sequence.min(FORK)
            } else {
                cut.sequence
            },
        ),
        (128, cut.sequence),
    ] {
        if start == 128 && (!side || through <= FORK) {
            continue;
        }
        for index in start..start + 64 {
            for (name, row) in m.read(index, through, w).unwrap() {
                let v = version(&row);
                assert_eq!(name, v.version.entity);
                assert_eq!(index, slot(start == 128, false, &name));
                rows.insert(name, v);
            }
        }
    }
    rows
}

fn check_history(h: &History, m: &Mount<'_>, checks: &mut Checks) {
    let keys: BTreeSet<_> = h
        .main_feed
        .iter()
        .chain(&h.side_feed)
        .flat_map(|t| &t.events)
        .map(|e| e.version.entity.as_str())
        .chain(["no-such-entity"])
        .collect();
    let ids: BTreeSet<_> = h
        .main_items
        .iter()
        .chain(&h.side_items)
        .map(|i| i.id.as_str())
        .chain(["no-such-request"])
        .collect();
    for (tip, items) in [(&h.main, &h.main_items), (&h.side, &h.side_items)] {
        for seq in 0..=tip.sequence {
            let cut = h.store.branch_pin(&tip.branch, Some(seq)).unwrap();
            let mut expected = BTreeMap::new();
            for &key in &keys {
                let want = h.store.branch_point(&cut, key, Selector::Latest).unwrap();
                let mut w = Reads::default();
                let got = latest(m, &cut, key, &mut w);
                assert_eq!(got, want, "{}@{seq} {key}", tip.branch);
                checks.add(&w);
                checks.largest_point_probes = checks.largest_point_probes.max(w.probes);
                checks.points += 1;
                if let Some(v) = want {
                    checks.tombstones += usize::from(v.version.operation.is_deleted());
                    checks.inherited += usize::from(v.origin_id != cut.branch_id);
                    expected.insert(key.to_owned(), v);
                } else {
                    checks.absent += 1;
                }
            }
            let mut w = Reads::default();
            let got = visible(m, &cut, &mut w);
            checks.add(&w);
            checks.largest_range_probes = checks.largest_range_probes.max(w.probes);
            assert_eq!(got, expected);
            for (lo, hi) in [("r2/0010", "r2/0022"), ("r0", "r9"), ("z", "zz")] {
                let live = |map: &BTreeMap<String, BranchVersion>| {
                    map.range(lo.to_owned()..hi.to_owned())
                        .any(|(_, v)| !v.version.operation.is_deleted())
                };
                assert_eq!(live(&got), live(&expected));
                checks.empty += usize::from(!live(&got));
                checks.ranges += 1;
            }
        }
        for &id in &ids {
            let side = tip.branch == "side";
            let mut w = Reads::default();
            let map = m.read(slot(side, true, id), u64::MAX, &mut w).unwrap();
            checks.add(&w);
            checks.receipts += 1;
            let expected = if side {
                h.store
                    .branch_outcome(&tip.branch, id)
                    .unwrap()
                    .map(|d| (d.outcome, Some(d.order)))
            } else {
                h.store.outcome(id).unwrap().map(|o| (o, None))
            };
            let found = map
                .get(id)
                .map(|s| serde_json::from_str::<Decision>(s).unwrap());
            assert_eq!(
                found.as_ref().map(|d| (d.outcome.clone(), d.order)),
                expected
            );
            if let Some(d) = found {
                let item = items.iter().find(|i| i.id == id).unwrap();
                assert_eq!(d.intent, intent(tip, item.base, &item.request));
                assert_ne!(
                    d.intent,
                    intent(
                        tip,
                        item.base,
                        &history::changed_intent(item.request.clone())
                    )
                );
                checks.changed_intent += 1;
                checks.nonwrites += usize::from(d.outcome.status != TransactionStatus::Committed);
            } else {
                checks.missing_ids += 1;
            }
        }
    }
}

fn one(slot: u16, through: u64, key: &str, value: &str) -> Updates {
    BTreeMap::from([(
        slot,
        (through, BTreeMap::from([(key.into(), value.into())])),
    )])
}

#[test]
fn original_records_after_writer_loss() {
    let h = history::build();
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Writer::new(dir.path(), h.main.store_id.0);
    let mut groups = 0;
    let mut cross_bucket = 0;
    let mut abandoned_bytes = 0;
    let mut largest_page = 0;
    for (i, updates) in fixture::submissions(&h).iter().enumerate() {
        let pair = PAIRS[i % 3];
        let excluded = 3 - pair[0] - pair[1];
        // This attempt cannot win. Its shadow can still be present when
        // the same local rank later activates a different transaction.
        let rival = one(
            slot(false, true, "no-such-request"),
            i as u64 + 1,
            "no-such-request",
            "unselected",
        );
        let draft = writer.prepare([excluded, pair[0]], &rival).unwrap();
        let before = writer.bytes;
        writer.stage(excluded, &draft).unwrap();
        abandoned_bytes += writer.bytes - before;
        writer.abandoned += 1;
        writer.commit(pair, updates).unwrap();
        largest_page = largest_page.max(writer.largest_page);
        cross_bucket += usize::from(updates.len() > 1);
        groups += 1;
    }
    assert_eq!(groups, 52);
    let grant = writer.barrier();
    let creation = json!({
        "groups":groups,"cross_bucket":cross_bucket,"abandoned":writer.abandoned,
        "abandoned_bytes":abandoned_bytes,"largest_page":largest_page,
        "logical_payload_bytes":fixture::plaintext_logical_bytes(&h),
        "staged_page_copies":writer.staged,"logical_written_after_format":writer.bytes,
        "writer_cell_reads":writer.work.cells,"writer_descriptor_reads":writer.work.descriptors,
        "writer_page_probes":writer.work.probes,"writer_page_bytes":writer.work.bytes,
        "local_ranks":writer.cut.ranks,
        "virtual_bytes":writer.sites.iter().map(|s|s.file.metadata().unwrap().len()).sum::<u64>()
    });
    drop(writer);
    let mut checks = Checks::default();
    for ids in PAIRS {
        let mount = Mount::open(dir.path(), ids, &grant).unwrap();
        check_history(&h, &mount, &mut checks);
    }
    assert_eq!(
        (checks.points, checks.receipts, checks.ranges),
        (3 * 6858, 3 * 74, 3 * 54 * 3)
    );
    assert_eq!((checks.nonwrites, checks.changed_intent), (24, 156));
    assert_eq!(checks.seal_reads, checks.cells);
    assert!(checks.descriptors <= checks.cells);
    let stress = faults::long_history();
    println!(
        "\nQOREDB_ANCHOR_FILES {}",
        json!({
            "schema":"qoredb-reference/anchor-files/v1","protocol_sha256":sha256_hex(PLAN),
            "synthetic":true,"deployment_authorized":false,"qualification_evidence":false,
            "promotion":false,"hardware_timing":false,
            "creation":creation,"checks":checks,"survivor_pairs":3,"seal_bytes_per_open":256,"stress":stress
        })
    );
}
