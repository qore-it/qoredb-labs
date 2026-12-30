//! No key map on the serving home. Success requires a separately
//! admitted, verified immutable archive and fresh placement evidence.
#[path = "folio/compare.rs"]
mod compare;
#[path = "folio/coverage.rs"]
mod coverage;
#[path = "anchors/fixture.rs"]
mod fixture;
#[path = "folio/geometry.rs"]
mod geometry;
#[path = "crossbar/history.rs"]
mod history;
#[path = "freeze_home/oracle.rs"]
mod oracle;
#[path = "folio/packing.rs"]
mod packing;
#[path = "folio/sector.rs"]
mod sector;
#[path = "folio/volume.rs"]
mod volume;

use geometry::{FULL, Layout, N, WIDTH, survivor_mask};
use history::History;
use packing::Query;
use qoredb::{Selector, TransactionStatus};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::fs;
use volume::{Gate, Home, Root, Work};

const PLAN: &[u8] = include_bytes!("../../../docs/research/folio-protocol.md");
const LAST: &str = "rq/0036";
const PROBE: Query<'static> = Query {
    side: false,
    key: "r0/0001",
    pin: 32,
    selector: Selector::Latest,
};

fn replay(h: &History, oracle: &oracle::Oracle, extra: &compare::Extra, split: bool) -> Value {
    let temp = tempfile::tempdir().unwrap();
    let [a, b, c, z] = ["a", "b", "c", "storage"].map(|name| {
        let path = temp.path().join(name);
        fs::create_dir(&path).unwrap();
        path
    });
    let layout = Layout {
        split,
        cyclic: true,
    };
    let source = packing::build(h, layout).unwrap();
    let bytes = 512 * N * layout.per_zone();
    let source_bytes = (layout.buckets(false) * WIDTH + layout.buckets(true)) * 512;
    assert_eq!(bytes * 3, source_bytes * 7);
    let seals = volume::write(&z, &layout.encode(&source.points, &source.receipts));
    let mut root = Root {
        layout,
        ids: [h.main.store_id, h.side.branch_id],
        seeds: source.seeds,
        seals,
        tail: None,
    };
    let checked = coverage::admit(&z, &root, &source).unwrap();
    assert_eq!(checked, 2 * bytes);
    root.seeds[1] ^= 1;
    assert!(coverage::admit(&z, &root, &source).is_err());
    root.seeds = source.seeds;
    let absence_keys = compare::negative_cover(h, root.seeds[1], layout.buckets(true));
    let last = source.last;
    let trials_per_seed = source.seeds.map(|v| v + 1);
    drop(source);
    let base = root.publish([&a, &b]);
    let old = Gate::selected(&root);
    let original = Home::open(&a, &z, FULL, &old).unwrap();
    let mut controls = Work::default();
    let miss = original.receipt(&old, false, LAST, &mut controls).unwrap();
    assert!(original.finish(&old, miss).unwrap().is_none());
    let stale = original.receipt(&old, false, LAST, &mut controls).unwrap();
    let private = original.receipt(&old, true, LAST, &mut controls).unwrap();
    assert!(original.finish(&old, private).unwrap().is_some());
    let acquisition = original.acquired;

    // One more decision, no change to either business head. Its
    // applied receipt moves with the root, not with the archive.
    root.tail = Some(last);
    let published = root.publish([&b, &c]);
    assert_eq!(published, base + 2 * 128);
    let mut current = Gate::selected(&root);
    assert!(original.finish(&current, stale).is_err());
    assert!(original.resolve(&current, PROBE, &mut controls).is_err());
    drop(original);
    fs::remove_dir_all(&b).unwrap();
    fs::remove_file(z.join("0.bin")).unwrap();
    assert!(Home::open(&c, &z, FULL, &current).is_err());
    let mut trials = vec![];
    for withheld in [4, 1] {
        let mask = survivor_mask(0, withheld);
        assert!(Home::open(&a, &z, mask, &current).is_err());
        assert!(Home::open(&c, &z, mask ^ (1 << 5), &current).is_err());
        let home = Home::open(&c, &z, mask, &current).unwrap();
        let now = home.receipt(&current, false, LAST, &mut controls).unwrap();
        assert_eq!(
            home.finish(&current, now)
                .unwrap()
                .unwrap()
                .1
                .outcome
                .status,
            TransactionStatus::ReadOnly
        );
        let (answers, price) = compare::verify(&home, &current, oracle, extra, withheld);
        let cost = home.acquired;
        let absent = compare::fresh_ids(&home, &current, &absence_keys, !split || withheld == 1);
        if split {
            if withheld == 4 {
                assert_eq!(price.largest_retry, 1);
            } else {
                assert_eq!((price.largest_hit, price.largest_miss), (3, 1));
            }
        }
        trials.push(json!({"withheld":withheld,"acquired":cost,"answers":answers,"io":price,"absent":absent}));
        let held = home.resolve(&current, PROBE, &mut controls).unwrap();
        let pending = home.receipt(&current, false, LAST, &mut controls).unwrap();
        current.permit(false);
        assert!(home.finish(&current, held).is_err());
        assert!(
            home.receipt(&current, false, "not-recorded", &mut controls)
                .is_err()
        );
        current.permit(true);
        assert!(home.finish(&current, pending).is_err());
        assert!(
            home.resolve(&current, Query { pin: 33, ..PROBE }, &mut controls)
                .is_err()
        );
    }
    let mask = survivor_mask(0, 1);
    let home = Home::open(&c, &z, mask, &current).unwrap();
    let held = home.resolve(&current, PROBE, &mut controls).unwrap();
    let path = z.join("2.bin");
    let mut damaged = fs::read(&path).unwrap();
    damaged[0] ^= 1;
    let perms = fs::metadata(&path).unwrap().permissions();
    fs::remove_file(&path).unwrap();
    fs::write(&path, damaged).unwrap();
    fs::set_permissions(path, perms).unwrap();
    assert!(home.finish(&current, held).is_err());
    assert!(Home::open(&c, &z, mask, &current).is_err());
    json!({
        "split":split,"buckets":[layout.buckets(false),layout.buckets(true)],
        "seed_trials":trials_per_seed,
        "old_entries":[133,51],"uncoded_bytes":source_bytes,
        "writes":bytes,"initial_readback":bytes,"admission_reads":checked,
        "original_acquisition":acquisition,"root_writes":[base,published],
        "root_readbacks":2*(base+published),"controls":controls,"trials":trials
    })
}

#[test]
fn selected_pages_from_surviving_storage() {
    let h = history::build();
    let oracle = oracle::collect(&h);
    let extras = compare::extra(&h);
    let cases = [false, true].map(|split| replay(&h, &oracle, &extras, split));
    println!(
        "\nQOREDB_FOLIO_FILES {}",
        json!({
            "schema":"qoredb-reference/folio-files/v1","protocol_sha256":sha256_hex(PLAN),
            "synthetic":true,"qualification_evidence":false,"promotion":false,
            "hardware_timing":false,"deployment_authorized":false,"logical_bytes":fixture::plaintext_logical_bytes(&h),
            "cases":cases,"geometry":coverage::all()
        })
    );
}

#[test]
fn resealing_incomplete_coverage_is_not_admission() {
    let h = history::build();
    let layout = Layout {
        split: true,
        cyclic: true,
    };
    let mut source = packing::build(&h, layout).unwrap();
    let i = packing::bucket(PROBE.key, source.seeds[0], source.points.len());
    let slot = packing::select(&source.points[i][0], PROBE)
        .unwrap()
        .unwrap()
        .slot;
    source.points[i][0][slot * 80..(slot + 1) * 80].fill(0);
    let bad = tempfile::tempdir().unwrap();
    let dir = bad.path();
    let seals = volume::write(dir, &layout.encode(&source.points, &source.receipts));
    let complete = packing::build(&h, layout).unwrap();
    // With the weakened installer all sectors and their digests agree.
    let root = Root {
        layout,
        ids: [h.main.store_id, h.side.branch_id],
        seeds: source.seeds,
        seals,
        tail: Some(source.last),
    };
    assert!(coverage::admit(dir, &root, &complete).is_err());
    let second = dir.join("peer");
    fs::create_dir(&second).unwrap();
    root.publish([dir, &second]);
    let gate = Gate::selected(&root);
    let home = Home::open(dir, dir, survivor_mask(0, 1), &gate).unwrap();
    let stale = home.resolve(&gate, PROBE, &mut Work::default()).unwrap();
    assert_eq!(
        home.finish(&gate, stale)
            .unwrap()
            .unwrap()
            .version
            .id
            .transaction,
        18
    );
    assert_eq!(
        h.store
            .branch_point(&h.main, PROBE.key, PROBE.selector)
            .unwrap()
            .unwrap()
            .version
            .id
            .transaction,
        27
    );
}
