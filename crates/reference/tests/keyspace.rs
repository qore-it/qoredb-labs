//! Generated Store outcomes, incrementally retired to independent key ranges.
#[path = "keyspace/authority.rs"]
mod authority;
#[path = "anchors/fixture.rs"]
mod fixture;
#[path = "folio/geometry.rs"]
mod geometry;
#[path = "crossbar/history.rs"]
mod history;
#[path = "keyspace/media.rs"]
mod media;
#[path = "folio/packing.rs"]
mod packing;
mod sector {
    pub type Page = [u8; 512];
}
#[path = "keyspace/tree.rs"]
mod tree;

use authority::{Gate, Snapshot, Trial};
use geometry::{FULL, N, WIDTH, survivor_mask};
use history::History;
use media::{Device, LAYOUT, Meter, STRIPE, digest};
use packing::{Receipt, Source};
use qoredb::{Selector, TransactionStatus};
use qoredb_goals::canonical::sha256_hex;
use sector::Page;
use serde_json::{Value, json};
use std::{fs, path::Path};
use tree::{Key, key, position};

const PLAN: &[u8] = include_bytes!("../../../docs/research/keyspace-protocol.md");
const JOINT: &[u8] = include_bytes!("../../../docs/research/second-growth-protocol.md");

fn ordered(src: &Source) -> Vec<Receipt> {
    let mut v = src
        .receipts
        .iter()
        .flat_map(|p| p.as_chunks::<128>().0)
        .filter(|r| r[0] != 0)
        .copied()
        .collect::<Vec<_>>();
    v.push(src.last);
    v.sort_unstable_by_key(position);
    assert!(v.iter().map(position).eq(1..=52));
    v
}

fn request(side: bool, id: &str) -> Key {
    let mut k = [0; 8];
    k[0] = 1 + u8::from(side);
    k[1..].copy_from_slice(id.as_bytes());
    k
}

fn retry_pass(h: &History, home: &Snapshot, gate: &Gate, media: &mut Device<'_>) -> Value {
    let ids = [h.main.store_id, h.side.branch_id];
    let mut nonwrites = 0;
    let mut peak = 0;
    let mut positions = vec![];
    for (side, tip, items) in [
        (false, &h.main, &h.main_items),
        (true, &h.side, &h.side_items),
    ] {
        for item in items {
            let k = request(side, &item.id);
            let intent = fixture::intent(tip, item.base, &item.request);
            let before = media.reads;
            let raw = home
                .resolve(gate, media, ids, k)
                .unwrap()
                .release(gate, Some(&intent))
                .unwrap()
                .unwrap();
            peak = peak.max(media.reads - before);
            let (pos, decision) =
                packing::decision(&raw, side, &item.id, ids[0], position(&raw) == 52)
                    .unwrap()
                    .unwrap();
            assert_eq!(decision.outcome, item.outcome);
            assert_eq!(decision.order, item.order);
            positions.push(pos);
            nonwrites += usize::from(item.outcome.sequence.is_none());
            let changed = history::changed_intent(item.request.clone());
            let different = fixture::intent(tip, item.base, &changed);
            assert_eq!(
                home.resolve(gate, media, ids, k)
                    .unwrap()
                    .release(gate, Some(&different)),
                Err("changed intent")
            );
        }
    }
    positions.sort_unstable();
    assert!(positions.iter().copied().eq(1..=52));
    assert_eq!(nonwrites, 8);
    let hits = media.reads;
    let mut peak_miss = 0;
    for side in [false, true] {
        for n in 0..38 {
            let id = match n {
                0 => "rq/0000".to_string(),
                1..=30 => format!("rq/{:03}{}", (n - 1) / 10, char::from(b'a' + (n - 1) % 10)),
                _ => format!("rq/{:04}", 100 + n),
            };
            let k = request(side, &id);
            let before = media.reads;
            assert!(
                home.resolve(gate, media, ids, k)
                    .unwrap()
                    .release(gate, None)
                    .unwrap()
                    .is_none()
            );
            peak_miss = peak_miss.max(media.reads - before);
        }
    }
    json!({"hit_and_changed_sectors":hits,"peak_hit":peak,
        "miss_sectors":media.reads-hits,"peak_miss":peak_miss,"nonwrites":nonwrites})
}

// Read-only point control. No body or event is copied by a split.
struct Points {
    zones: [Vec<Page>; N],
    seed: u32,
}
impl Points {
    fn freeze(src: &Source) -> Self {
        let mut zones = LAYOUT.encode(&src.points, &src.receipts);
        for file in &mut zones {
            // The fixture's old retry plane must not help a lookup.
            file.truncate(LAYOUT.receipt_base());
        }
        Self {
            zones,
            seed: src.seeds[0],
        }
    }
    fn pins(&self, h: &History, home: &Snapshot, mask: u16) -> u64 {
        let mut reads = 0;
        for (side, tip) in [(false, &h.main), (true, &h.side)] {
            for name in ["r0/0001", "r2/0002", "unknown"] {
                let bucket = packing::bucket(name, self.seed, LAYOUT.buckets(false));
                let mut get = |lane| {
                    assert!(lane < WIDTH);
                    LAYOUT
                        .read(bucket, lane, mask, |z, off| {
                            assert_ne!(mask & (1 << z), 0);
                            reads += 1;
                            Ok(self.zones[z][off])
                        })
                        .unwrap()
                };
                for pin in [8, 13, tip.sequence] {
                    for selector in [Selector::Latest, Selector::EventTime(60)] {
                        let q = packing::Query {
                            side,
                            pin,
                            key: name,
                            selector,
                        };
                        let got = packing::select(&get(0), q).unwrap().map(|target| {
                            let i = 2 * target.slot + 1;
                            target.hydrate(home.ids, [get(i), get(i + 1)]).unwrap()
                        });
                        let cut = h.store.branch_pin(&tip.branch, Some(pin)).unwrap();
                        assert_eq!(got, h.store.branch_point(&cut, name, selector).unwrap());
                    }
                }
            }
        }
        reads
    }
}

fn forgery(t: &mut Trial<'_>) {
    assert_eq!(t.state.tree.through, 2);
    for omit in [true, false] {
        let mut bad = t.stage();
        let page = &mut bad.batch.pages[0];
        if omit {
            page[256..384].fill(0);
        } else {
            page[8] ^= 1;
        }
        bad.batch.selected.top.as_mut().unwrap().hash = digest(page);
        t.store(&bad);
        assert_eq!(t.select(&bad), Err("bad stripe"));
        t.abandon(bad);
    }
    let pending = t.stage();
    t.store(&pending);
    t.gate.permit(false);
    t.gate.permit(true);
    assert_eq!(t.select(&pending), Err("old owner or cut"));
    t.abandon(pending);
}

fn load(t: &mut Trial<'_>, rows: &[Receipt]) -> u64 {
    let mut replay = t.device(FULL);
    for (i, &row) in rows[..50].iter().enumerate() {
        t.append(row).unwrap();
        if i == 2 {
            forgery(t);
        }
        let older = (i == 4).then(|| t.stage());
        if let Some(a) = &older {
            assert_eq!(a.batch.leaves, 2);
            t.store(a);
        }
        let job = t.stage();
        t.store(&job);
        t.select(&job).unwrap();
        if let Some(a) = older {
            assert_eq!(t.select(&a), Err("old owner or cut"));
            t.abandon(a);
        }
        // Detect dropped off-path subtrees independently of construction.
        for old in &rows[..=i] {
            replay.touched.clear();
            assert_eq!(
                t.state.tree.find(key(old), &mut replay).unwrap().as_ref(),
                Some(old)
            );
        }
    }
    t.append(rows[50]).unwrap();
    let a = Snapshot::open(t.dir, "A", &t.gate).unwrap();
    let last = rows[51];
    let mut pending = || a.resolve(&t.gate, &mut replay, a.ids, key(&last)).unwrap();
    assert_eq!(pending().release(&t.gate, None), Ok(None));
    let stale = pending();
    let other = request(true, "rq/0036");
    assert!(
        a.resolve(&t.gate, &mut replay, a.ids, other)
            .unwrap()
            .release(&t.gate, None)
            .unwrap()
            .is_some()
    );
    let first = t.stage();
    t.store(&first);
    // The next protected read-only outcome lands before the cold switch.
    t.append(last).unwrap();
    assert_eq!(stale.release(&t.gate, None), Err("stale answer"));
    t.select(&first).unwrap();
    let selected = Snapshot::open(t.dir, "C", &t.gate).unwrap();
    assert_eq!(selected.tail, [last]);
    let credit = |covered: u64, offer: u64| {
        52u64
            .checked_sub(covered)
            .and_then(|gap| gap.checked_add(offer))
            .is_some_and(|v| v <= 8)
    };
    assert!(!credit(selected.tree.through, 8));
    assert!(credit(
        selected.tree.through + selected.tail.len() as u64,
        8
    ));
    assert_eq!(t.append(last), Err("already decided"));
    let last_job = t.stage();
    t.store(&last_job);
    t.select(&last_job).unwrap();
    assert_eq!(t.append(last), Err("already decided"));
    assert_eq!(t.state.tree.through, 52);
    assert!(t.state.tail.is_empty());
    assert_eq!(t.state.tree.height, 3);
    replay.reads
}

fn check_losses(dir: &Path, h: &History, points: &Points, gate: &mut Gate) -> Value {
    fs::remove_file(dir.join("B")).unwrap();
    assert!(Snapshot::open(dir, "B", gate).is_err());
    assert!(Snapshot::open(dir, "A", gate).is_err());
    let mut counts = [0; 2];
    let mut maxima = [0; 2];
    let mut misses = [0; 2];
    let mut reads = [0; 2];
    let mut passes = vec![];
    for (a, b) in geometry::pairs() {
        let home = Snapshot::open(dir, "C", gate).unwrap();
        let mask = survivor_mask(a, b);
        let mut media = Device {
            dir,
            mask,
            reads: 0,
            touched: vec![],
        };
        let pass = retry_pass(h, &home, gate, &mut media);
        let r = usize::from(geometry::class_of(a, b) == 4);
        counts[r] += 1;
        maxima[r] = maxima[r].max(pass["peak_hit"].as_u64().unwrap());
        misses[r] = misses[r].max(pass["peak_miss"].as_u64().unwrap());
        reads[r] += media.reads;
        if a == 0 && matches!(b, 1 | 4) {
            passes.push(json!({"loss":[a,b],"retries":pass,
                "point_sectors":points.pins(h,&home,mask)}));
        }
    }
    assert_eq!(counts, [96, 24]);
    assert_eq!(maxima[0], 3);
    assert!(maxima[1] > 3);
    assert_eq!(misses[0], 3);
    json!({"pairs":counts,"peak":maxima,"peak_miss":misses,"total_reads":reads,"examples":passes})
}

fn failures(dir: &Path, gate: &mut Gate) {
    let home = Snapshot::open(dir, "C", gate).unwrap();
    let mut media = Device {
        dir,
        mask: FULL,
        reads: 0,
        touched: vec![],
    };
    let k = request(false, "rq/0036");
    let [a, b] = home.ids;
    assert!(matches!(
        home.resolve(gate, &mut media, [b, a], k),
        Err("wrong scope")
    ));
    let mut get = |g: &Gate| home.resolve(g, &mut media, home.ids, k);
    let stale = get(gate).unwrap();
    gate.permit(false);
    assert!(get(gate).is_err());
    gate.permit(true);
    assert_eq!(stale.release(gate, None), Err("stale answer"));
    let waiting = get(gate).unwrap();
    let stripe = home.tree.top.unwrap().at / 3;
    for site in 0..N {
        let role = media::role(dir, stripe, site);
        if let Ok(mut raw) = fs::read(&role) {
            raw.fill(0);
            fs::write(role, raw).unwrap();
        }
    }
    assert_eq!(waiting.release(gate, None), Err("lost selected bytes"));
    assert!(matches!(get(gate), Err("corrupt page")));
    for site in 0..N {
        let role = media::role(dir, stripe, site);
        if role.exists() {
            fs::remove_file(role).unwrap();
        }
    }
    assert!(matches!(get(gate), Err("incomplete coverage")));
}

#[test]
fn bounded_addresses_stop_before_reuse() {
    let mut m = Meter::default();
    for i in 0..85 {
        assert_eq!(m.reserve(1, 255).unwrap(), 3 * i);
    }
    assert_eq!(m.reserve(1, 255), Err("address limit"));
    assert_eq!(m.reserve(1, u64::MAX), Ok(255));
    m.next = u64::MAX;
    assert_eq!(m.reserve(1, u64::MAX), Err("address overflow"));
}

#[test]
fn one_archive_no_run_labels() {
    let h = history::build();
    let src = packing::build(&h, LAYOUT).unwrap();
    let points = Points::freeze(&src);
    let rows = ordered(&src);
    assert_eq!(
        h.main_items.last().unwrap().outcome.status,
        TransactionStatus::ReadOnly
    );
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut t = Trial::new(dir, [h.main.store_id, h.side.branch_id]);
    let oracle_reads = load(&mut t, &rows);
    let m = &t.meter;
    assert_eq!(m.writes - m.collected, t.collect_entries() as u64 * STRIPE);
    assert_eq!(t.leaves + t.nodes - t.retired, t.live_pages());
    let work = json!({"leaf_writes":t.leaves,"internal_writes":t.nodes,
        "leaf_splits":t.splits,"height_changes":t.heights,"selected_replaced":t.retired,
        "cold_writes":m.writes,"cold_checked":m.readback,"freed":m.collected,
        "peak_cold":m.peak,"pages_live":t.live_pages(),"stripes_live":t.collect_entries(),"peak_selected_and_next":t.peak_roles,
        "cold_build_sectors":m.fetched,"oracle_sectors":oracle_reads,
        "two_home_writes":t.gate.home_bytes,"open_bytes":authority::HEAD});
    let mut gate = std::mem::take(&mut t.gate);
    drop((t, src, rows));
    let cases = check_losses(dir, &h, &points, &mut gate);
    failures(dir, &mut gate);
    println!(
        "\nQOREDB_KEYSPACE {}",
        json!({"schema":"qoredb-reference/keyspace/v1",
        "protocol_sha256":sha256_hex(PLAN),"joint_protocol_sha256":sha256_hex(JOINT),
        "synthetic":true,"hardware_timing":false,"qualification_evidence":false,
        "promotion":false,"deployment_authorized":false,
        "logical_payload":fixture::plaintext_logical_bytes(&h),
        "positions":52,"fresh_per_pair":76,"work":work,"loss":cases})
    );
}
