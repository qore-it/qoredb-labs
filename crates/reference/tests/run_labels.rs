//! Check static member-only routing under the Folio loss classes.
#[path = "run_labels/bank.rs"]
mod bank;
#[path = "anchors/fixture.rs"]
mod fixture;
#[path = "folio/geometry.rs"]
mod geometry;
#[path = "crossbar/history.rs"]
mod history;
#[path = "run_labels/map.rs"]
mod map;
#[path = "folio/packing.rs"]
mod packing;
#[path = "run_labels/route.rs"]
mod route;
#[path = "folio/sector.rs"]
mod sector;
#[path = "run_labels/view.rs"]
mod view;

use bank::LAYOUT;
use geometry::{FULL, N, survivor_mask};
use history::History;
use qoredb::{Selector, TransactionStatus};
use qoredb_goals::canonical::sha256_hex;
use route::{Policy, RUNS, Route};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use view::{Gate, Home, Selection};

const PLAN: &[u8] = include_bytes!("../../../docs/research/run-labels-protocol.md");
const LAST: &str = "rq/0036";

fn verify(
    h: &History,
    home: &Home,
    g: &Gate,
    absent: &[String],
    mode: Policy,
    withheld: usize,
) -> Value {
    let mut reads = 0;
    let mut positions = BTreeSet::new();
    let mut worst = 0;
    let mut nonwrites = 0;
    for (side, tip, items) in [
        (false, &h.main, &h.main_items),
        (true, &h.side, &h.side_items),
    ] {
        for item in items {
            let start = reads;
            let p = home.resolve(g, side, &item.id, &mut reads).unwrap();
            let (ordinal, got) = home.finish(g, p).unwrap().unwrap();
            assert_eq!(got.outcome, item.outcome);
            assert_eq!(got.intent, fixture::intent(tip, item.base, &item.request));
            assert_eq!(got.order, item.order);
            let changed = history::changed_intent(item.request.clone());
            assert_ne!(got.intent, fixture::intent(tip, item.base, &changed));
            assert!(positions.insert(ordinal));
            if got.outcome.sequence.is_none() {
                nonwrites += 1;
            }
            if ordinal == 52 {
                assert_eq!(
                    (side, item.id.as_str(), got.outcome.status),
                    (false, LAST, TransactionStatus::ReadOnly)
                );
            }
            worst = worst.max(reads - start);
        }
    }
    assert!(positions.iter().copied().eq(1..=52));
    assert_eq!(nonwrites, 8);
    let mut misses = 0;
    let mut peak = 0;
    for name in absent {
        let start = misses;
        let pending = home.resolve(g, false, name, &mut misses).unwrap();
        assert!(home.finish(g, pending).unwrap().is_none());
        peak = peak.max(misses - start);
    }
    match mode {
        Policy::One => assert_eq!(peak, if withheld == 1 { 3 } else { 1 }),
        Policy::BasePlus => assert_eq!(peak, if withheld == 1 { 4 } else { 2 }),
        Policy::Directory => assert_eq!(peak, 0),
        Policy::Every => assert_eq!(peak, if withheld == 1 { 22 } else { 8 }),
        Policy::Filter => assert!(peak > 0),
    }
    let mut point_reads = 0;
    let mut checks = 0;
    for (side, tip) in [(false, &h.main), (true, &h.side)] {
        for key in ["r0/0001", "r2/0002", "unknown"] {
            for pin in [8, 13, tip.sequence] {
                let cut = h.store.branch_pin(&tip.branch, Some(pin)).unwrap();
                for selector in [Selector::Latest, Selector::EventTime(60)] {
                    let wanted = h.store.branch_point(&cut, key, selector).unwrap();
                    let got = home
                        .point(
                            g,
                            packing::Query {
                                side,
                                pin,
                                key,
                                selector,
                            },
                            &mut point_reads,
                        )
                        .unwrap();
                    assert_eq!(got, wanted);
                    checks += 1;
                }
            }
        }
    }
    let width = qoredb_goals::synthesis::resident::WIDTH;
    let charge = |installed: &BTreeSet<u64>| {
        (1..=52 + width as u64)
            .filter(|i| !installed.contains(i))
            .count()
    };
    let ready = charge(&positions);
    positions.remove(&52);
    let gap = charge(&positions);
    assert_eq!((ready, gap), (8, 9));
    json!({"withheld":withheld,"reopen":home.acquired,"exact":52,"nonwrites":nonwrites,
        "retry_reads":reads,"max_retry":worst,"changed_intents":52,"fresh_misses":absent.len(),
        "miss_reads":misses,"max_miss":peak,"points":checks,"point_reads":point_reads,
        "next_direct":ready,"next_with_gap":gap})
}

fn reject_faults(sel: &mut Selection, source: &packing::Source, dir: &Path) {
    let (entries, _) = bank::split(source);
    let bad = |v: &Selection| Gate::admit(v, sel.ids, 51, source, dir).is_err();
    assert!(Gate::admit(sel, sel.ids, 52, source, dir).is_err());
    assert!(Gate::admit(sel, [sel.ids[1], sel.ids[0]], 51, source, dir).is_err());
    let mut wrong = entries.clone();
    wrong[0].1 = 1;
    sel.route = Route::build(Policy::One, &wrong);
    assert_eq!(sel.route.candidates(&entries[0].0), [1]);
    // The wrong page is genuine but says "absent" for a real member.
    let bank = bank::Bank::open(dir, &sel.seals, survivor_mask(0, 1)).unwrap();
    let key = entries[0].0;
    let id = std::str::from_utf8(&key[1..]).unwrap();
    for r in [1, 0] {
        let page = bank.page(r, id, sel.seeds[1], &mut 0).unwrap();
        let found = page.as_chunks::<128>().0.iter().any(|row| row[..8] == key);
        assert_eq!(found, r == 0);
    }
    assert!(bad(sel));
    let dropped = (0..entries.len())
        .find_map(|i| {
            let mut missing = entries.clone();
            let (key, r) = missing.remove(i);
            let map = Route::build(Policy::One, &missing);
            (!map.candidates(&key).contains(&r)).then_some(map)
        })
        .unwrap();
    sel.route = dropped;
    assert!(bad(sel));
    sel.route = Route::build(Policy::One, &entries);
    sel.seeds[1] ^= 1;
    assert!(bad(sel));
    sel.seeds = source.seeds;
}

// Select questions only. The reader gets no true labels, membership
// list or unverified directory from the generator.
fn challenges(h: &History, route: &Route, src: &packing::Source) -> (Vec<String>, usize) {
    let mut occupied = 0;
    let mut keys = BTreeMap::new();
    let (_, tables) = bank::split(src);
    for i in 0..4096 {
        let name = format!("m/{i:05}");
        let bucket = packing::bucket(&name, src.seeds[1], LAYOUT.buckets(true));
        let r = route.candidates(&route::key(false, &name))[0];
        let at = bucket / 3 * 3 + (bucket % 3 + usize::from(r != 0)) % 3;
        let nonempty = tables[r as usize][at][0] != 0;
        if nonempty {
            occupied += 1;
        }
        let n = bank::sectors(survivor_mask(0, 1), r, &name, src.seeds[1]);
        keys.entry((bucket, nonempty, n)).or_insert(name);
    }
    assert!(occupied > 0 && keys.keys().any(|&(_, hit, _)| hit));
    let ids = keys.into_values().collect::<Vec<_>>();
    assert!(ids.iter().all(|k| h.store.outcome(k).unwrap().is_none()));
    (ids, occupied)
}

fn trial(h: &History, mode: Policy) -> Value {
    let tmp = tempfile::tempdir().unwrap();
    let [a, b, c, dir] = ["a", "b", "c", "cold"].map(|s| {
        let p = tmp.path().join(s);
        fs::create_dir(&p).unwrap();
        p
    });
    let src = packing::build(h, LAYOUT).unwrap();
    let (entries, tables) = bank::split(&src);
    let seals = bank::store(&dir, &src, &tables);
    fs::File::open(&dir).unwrap().sync_all().unwrap();
    let data_bytes = seals[0].iter().map(|s| s.count * 512).sum::<usize>();
    let extension_bytes = seals[1..]
        .iter()
        .flatten()
        .map(|s| s.count * 512)
        .sum::<usize>();
    assert_eq!(extension_bytes, 7 * N * 7 * 512);
    let ids = [h.main.store_id, h.side.branch_id];
    let mut sel = Selection {
        ids,
        seeds: src.seeds,
        seals,
        mode,
        route: Route::build(mode, &entries),
        tail: None,
    };
    let (absent, occupied) = challenges(h, &Route::build(Policy::One, &entries), &src);
    if mode == Policy::One {
        reject_faults(&mut sel, &src, &dir);
    }
    let (first, check) = Gate::admit(&sel, ids, 51, &src, &dir).unwrap();
    let base = sel.install([&a, &b]);
    let old = Home::open(&dir, &a, &first, FULL).unwrap();
    let mut work = 0;
    let absent_then = old.resolve(&first, false, LAST, &mut work).unwrap();
    assert!(old.finish(&first, absent_then).unwrap().is_none());
    let stale = old.resolve(&first, false, LAST, &mut work).unwrap();
    let other = old.resolve(&first, true, LAST, &mut work).unwrap();
    assert!(old.finish(&first, other).unwrap().is_some());
    sel.tail = Some(src.last);
    let (mut gate, check2) = Gate::admit(&sel, ids, 52, &src, &dir).unwrap();
    let current = sel.install([&b, &c]);
    assert_eq!(current, base + 2 * 128);
    assert!(old.finish(&gate, stale).is_err());
    let original = old.acquired;
    drop(old);
    let route_bytes = sel.route.encode().len();
    let shape = sel.route.shape();
    if mode == Policy::One {
        let mut bad = sel.bytes();
        // Visible root and previous member set, corrupted packed route.
        let changed = bad.len() - route_bytes + 20;
        bad[changed] ^= 1;
        fs::write(a.join("current"), &bad).unwrap();
        assert!(Home::open(&dir, &a, &gate, FULL).is_err());
    }
    drop((sel, entries, src, tables));
    fs::remove_dir_all(b).unwrap();
    for r in 0..RUNS {
        fs::remove_file(dir.join(format!("{r}/0.bin"))).unwrap();
    }
    assert!(Home::open(&dir, &c, &gate, FULL).is_err());
    let mut passes = vec![];
    for withheld in [4, 1] {
        let mask = survivor_mask(0, withheld);
        assert!(Home::open(&dir, &a, &gate, mask).is_err());
        let home = Home::open(&dir, &c, &gate, mask).unwrap();
        passes.push(verify(h, &home, &gate, &absent, mode, withheld));
        let pending = home.resolve(&gate, false, LAST, &mut work).unwrap();
        gate.permit(false);
        assert!(home.resolve(&gate, false, &absent[0], &mut work).is_err());
        gate.permit(true);
        assert!(home.finish(&gate, pending).is_err());
    }
    let mask = survivor_mask(0, 1);
    let service = Home::open(&dir, &c, &gate, mask).unwrap();
    let held = service.resolve(&gate, false, LAST, &mut work).unwrap();
    fs::remove_file(dir.join("7/2.bin")).unwrap();
    assert!(service.finish(&gate, held).is_err());
    assert!(Home::open(&dir, &c, &gate, mask).is_err());
    json!({"mode":format!("{mode:?}"),"packed_route_bytes":route_bytes,"map_cells":shape.0,
        "map_attempts":shape.1,"base_with_points":data_bytes,"seven_additions":extension_bytes,
        "write_readback":data_bytes+extension_bytes,"admission_reads":check+check2,
        "initial_open":original,"replicated_head_writes":base+current,"publication_readbacks":2*(base+current),
        "other_control_reads":work,"nonmember_occupied_of_4096":occupied,"passes":passes})
}

#[test]
fn run_selection_is_not_membership() {
    let h = history::build();
    let cases = route::ALL.map(|mode| trial(&h, mode));
    let entries = bank::split(&packing::build(&h, LAYOUT).unwrap()).0;
    let (staggered, aligned) = bank::compare_pairs();
    println!(
        "\nQOREDB_RUN_FILES {}",
        json!({
            "schema":"qoredb-reference/run-files/v1","protocol_sha256":sha256_hex(PLAN),
            "synthetic":true,"hardware_timing":false,"qualification_evidence":false,"promotion":false,
            "deployment_authorized":false,"payload":fixture::plaintext_logical_bytes(&h),
            "staggered_pair_peak":staggered,"aligned_peak":aligned,"loss_pairs":geometry::pairs().count(),
            "all_rebuilds":route::turnover(&entries,false),"delta_rebuilds":route::turnover(&entries,true),
            "cases":cases
        })
    );
}
