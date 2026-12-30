//! File trial for the slot boundary: mutable directory, dense capsules.
macro_rules! ensure {
    ($cond:expr, $err:expr) => {
        if !$cond {
            return Err($err);
        }
    };
}
#[path = "slot/codec.rs"]
mod codec;
#[path = "slot/files.rs"]
mod files;
#[path = "anchors/fixture.rs"]
mod fixture;
#[path = "crossbar/history.rs"]
mod history;
#[path = "slot/install.rs"]
mod install;
#[path = "slot/root.rs"]
mod root;
#[path = "slot/support.rs"]
mod support;

use codec::{CAPSULE, Capsule, HOT, LEAF, MAX_ENTRIES, SECTOR, map_name};
use qoredb::{Cut, Error};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use support::*;

#[test]
fn slot_file_trial() {
    let mut h = history::build();
    let rows = fixture_rows(&h);
    let capsules: Vec<Capsule> = rows.iter().map(|(_, c)| *c).collect();
    let mut main_map = BTreeMap::new();
    for item in &h.main_items {
        assert!(main_map.insert(item.id.clone(), item).is_none());
    }
    let mut side_map = BTreeMap::new();
    for item in &h.side_items {
        assert!(side_map.insert(item.id.clone(), item).is_none());
    }
    let mut nonwrites = 0;
    for (original, capsule) in &rows {
        assert_eq!(
            *capsule,
            capsule_from(original, capsule.scope, capsule.position)
        );
        assert_eq!(Capsule::decode(&capsule.encode()).unwrap(), *capsule);
        assert_eq!(
            Capsule::from_receipt(&reassemble(capsule).unwrap()).unwrap(),
            *capsule
        );
        let side = capsule.scope == 2;
        let id = std::str::from_utf8(&capsule.name[9..16]).unwrap();
        let item = if side { &side_map[id] } else { &main_map[id] };
        assert_eq!(original.outcome, item.outcome);
        assert_eq!(original.order, item.order);
        let tip = if side { &h.side } else { &h.main };
        assert_eq!(
            original.intent,
            fixture::intent(tip, item.base, &item.request)
        );
        if side {
            let stored = h.store.branch_outcome("side", id).unwrap().unwrap();
            assert_eq!(stored.outcome, item.outcome);
            assert_eq!(stored.order, item.order.unwrap());
        } else {
            assert_eq!(h.store.outcome(id).unwrap().unwrap(), item.outcome);
        }
        nonwrites += usize::from(item.outcome.sequence.is_none());
    }
    assert_eq!(nonwrites, 8);
    let mut ordinary_retries = 0;
    for item in &h.main_items {
        let base = Cut {
            store_id: h.main.store_id,
            sequence: item.base,
        };
        assert_eq!(h.store.transact(base, &item.request).unwrap(), item.outcome);
        let changed = history::changed_intent(item.request.clone());
        assert!(matches!(
            h.store.transact(base, &changed),
            Err(Error::RequestConflict)
        ));
        ordinary_retries += 1;
    }
    for item in &h.side_items {
        let mut base = h.side.clone();
        base.sequence = item.base;
        let got = h.store.branch_transact(&base, &item.request).unwrap();
        assert_eq!(got.outcome, item.outcome);
        assert_eq!(Some(got.order), item.order);
        let changed = history::changed_intent(item.request.clone());
        assert!(matches!(
            h.store.branch_transact(&base, &changed),
            Err(Error::RequestConflict)
        ));
        ordinary_retries += 1;
    }
    assert_eq!(ordinary_retries, 52);
    let main_names: BTreeSet<_> = capsules
        .iter()
        .filter(|c| c.scope == 1)
        .map(|c| c.name)
        .collect();
    let side_names: BTreeSet<_> = capsules
        .iter()
        .filter(|c| c.scope == 2)
        .map(|c| c.name)
        .collect();
    let shared = main_names.intersection(&side_names).count();
    let last_name = map_name("rq/0036").unwrap();
    assert!(shared > 0 && main_names.contains(&last_name) && side_names.contains(&last_name));
    let repeated: Vec<_> = (0..MAX_ENTRIES)
        .map(|i| {
            let mut id = [0u8; 16];
            id[9..16].copy_from_slice(format!("q/{i:05}").as_bytes());
            (id, i as u64 + 1)
        })
        .collect();
    let full = codec::Leaf::new(1, repeated).unwrap();
    let extra_id = map_name("rq/9999").unwrap();
    let (left, right) = full.split_overflow(extra_id, 22).unwrap();
    let mut all = left.entries;
    assert_eq!(right.entries.len(), 11);
    all.extend(right.entries);
    all.sort_by_key(|e| e.0);
    assert_eq!(all.len(), 22);
    assert!(all.contains(&(extra_id, 22)));
    let (mut late_a, mut late_b) = ([0u8; 16], [0u8; 16]);
    late_a[15] = 1;
    late_b[15] = 2;
    let late = codec::Leaf::new(1, vec![(late_b, 9), (late_a, 8)]).unwrap();
    let late = codec::Leaf::decode(&late.encode().unwrap()).unwrap();
    assert_eq!((late.find(&late_a), late.find(&late_b)), (Some(8), Some(9)));

    let tmp = tempfile::tempdir().unwrap();
    let (cold, ha, hb) = (
        tmp.path().join("cold"),
        tmp.path().join("a"),
        tmp.path().join("b"),
    );
    for path in [&cold, &ha, &hb] {
        fs::create_dir(path).unwrap();
    }
    let ids = [h.main.store_id.0, h.side.branch_id.0];
    let mut meter = root::Meter::default();
    let root51 = install::stage_cold(&cold, ids, &capsules[..51], &mut meter).unwrap();
    assert_eq!(
        (root51.through, root51.leaves.len(), root51.encode().len()),
        (51, 3, 582)
    );
    let mut gate = root::Gate::selected(&root51);
    gate.publish(&root51, &root51, &[&ha, &hb], &mut meter)
        .unwrap();
    let initial_caps = fs::read(cold.join("capsules.bin")).unwrap();
    assert_eq!(initial_caps.len(), 51 * CAPSULE);
    let home = open(&ha, &cold, &gate, &mut meter).unwrap();
    assert_eq!(home.coverage().unwrap(), 51);
    err(root::admit_positions(51, 52, 8), "ninth");
    assert_eq!(root::admit_positions(52, 52, 8), Ok(8));
    err(root::admit_positions(0, 1, u64::MAX), "pos-wrap");
    err(root::capsule_offset(u64::MAX), "ord-wrap");

    let (mut positions, mut exact) = (BTreeSet::new(), 0);
    for capsule in &capsules[..51] {
        let side = capsule.scope == 2;
        let id = std::str::from_utf8(&capsule.name[9..16]).unwrap();
        let intent = capsule.intent_hex();
        let pending = resolve(&home, &gate, side, id, &mut meter).unwrap();
        let (position, got) = home.finish(&gate, pending, Some(&intent)).unwrap().unwrap();
        assert_eq!((position, got), (capsule.position, *capsule));
        positions.insert(position);
        exact += 1;
        let pending = resolve(&home, &gate, side, id, &mut meter).unwrap();
        assert_eq!(home.finish(&gate, pending, Some("wrong")), Err("intent"));
    }
    assert_eq!((exact, positions), (51, (1..=51).collect()));
    let miss51 = resolve(&home, &gate, false, "rq/0036", &mut meter).unwrap();
    assert!(home.finish(&gate, miss51, None).unwrap().is_none());
    let side_hit = resolve(&home, &gate, true, "rq/0036", &mut meter).unwrap();
    let stale_neg = resolve(&home, &gate, false, "rq/0036", &mut meter).unwrap();
    let plan = files::stage_split(&cold, &root51, 1, last_name, &gate, &mut meter).unwrap();
    check_plan(&cold, &gate, &plan, &mut meter);
    let writes = meter.capsule_write;
    let hot_root = root51.with_tail(capsules[51]).unwrap();
    assert_eq!(
        (
            hot_root.through,
            hot_root.tail.len(),
            hot_root.encode().len()
        ),
        (51, 1, 686)
    );
    gate.publish(&root51, &hot_root, &[&ha, &hb], &mut meter)
        .unwrap();
    err(
        gate.publish(&root51, &plan.after, &[&ha, &hb], &mut meter),
        "stale",
    );
    assert_eq!(meter.capsule_write, writes);
    err(
        files::select_plan(&cold, &gate, &hot_root, &plan, &mut meter),
        "old-owner",
    );
    files::abandon_plan(&plan, &mut meter);
    err(
        resolve(&home, &gate, false, "rq/0036", &mut meter),
        "stale-root",
    );
    assert_eq!(home.finish(&gate, stale_neg, None), Err("stale"));
    assert_eq!(home.finish(&gate, side_hit, None), Err("stale"));

    let hot = open(&hb, &cold, &gate, &mut meter).unwrap();
    assert_eq!(hot.root(), &hot_root);
    let before = (meter.leaf_read_sectors, meter.capsule_read_sectors);
    let pending = resolve(&hot, &gate, false, "rq/0036", &mut meter).unwrap();
    let got = hot
        .finish(&gate, pending, Some(&capsules[51].intent_hex()))
        .unwrap()
        .unwrap();
    assert_eq!(got, (52, capsules[51]));
    assert_eq!(
        (meter.leaf_read_sectors, meter.capsule_read_sectors),
        before
    );
    assert_eq!(root::admit_positions(hot.coverage().unwrap(), 52, 8), Ok(8));
    let side_pending = resolve(&hot, &gate, true, "rq/0036", &mut meter).unwrap();
    let side_52 = hot.finish(&gate, side_pending, None).unwrap().unwrap();
    assert_eq!((side_52.1.scope, side_52.1 == capsules[51]), (2, false));
    assert_eq!(fs::read(cold.join("capsules.bin")).unwrap(), initial_caps);

    let writes = meter.capsule_write;
    let root52 = files::archive_tail(&cold, &hot_root, &capsules[51], &gate, &mut meter).unwrap();
    let prior = open(&ha, &cold, &gate, &mut meter).unwrap();
    let p = prior.resolve(&gate, false, "rq/0032", &mut meter).unwrap();
    assert_eq!(prior.finish(&gate, p, None).unwrap().unwrap().0, 51);
    assert_eq!(meter.capsule_write - writes, CAPSULE as u64);
    let final_caps = fs::read(cold.join("capsules.bin")).unwrap();
    assert_eq!(final_caps.len(), 52 * CAPSULE);
    assert_eq!(&final_caps[..initial_caps.len()], &initial_caps[..]);
    assert_eq!(
        (root52.through, root52.tail.len(), root52.leaves.len()),
        (52, 0, 4)
    );
    assert_eq!(root52.encode().len(), 639);
    assert!(root52.encode().len() < capsules.len() * codec::ENTRY);
    gate.publish(&hot_root, &root52, &[&ha, &hb], &mut meter)
        .unwrap();
    assert_eq!((meter.retired_pages, meter.abandoned_pages), (1, 2));
    assert_eq!(
        fs::metadata(cold.join("directory.bin")).unwrap().len(),
        7 * LEAF as u64
    );

    let fin = open(&ha, &cold, &gate, &mut meter).unwrap();
    assert_eq!(fin.root(), &root52);
    let (mut final_positions, mut straddles) = (BTreeSet::new(), 0);
    for (original, capsule) in &rows {
        let side = capsule.scope == 2;
        let id = std::str::from_utf8(&capsule.name[9..16]).unwrap();
        let before = meter.capsule_read_sectors;
        let pending = resolve(&fin, &gate, side, id, &mut meter).unwrap();
        let (position, got) = fin
            .finish(&gate, pending, Some(&capsule.intent_hex()))
            .unwrap()
            .unwrap();
        assert_eq!((position, got), (capsule.position, *capsule));
        let sectors = meter.capsule_read_sectors - before;
        assert_eq!(sectors, capsule_sectors(capsule.position));
        straddles += usize::from(sectors == 2);
        final_positions.insert(position);
        let item = if side { &side_map[id] } else { &main_map[id] };
        let tip = if side { &h.side } else { &h.main };
        let other = fixture::intent(
            tip,
            item.base,
            &history::changed_intent(item.request.clone()),
        );
        let pending = fin.resolve(&gate, side, id, &mut meter).unwrap();
        assert_eq!(fin.finish(&gate, pending, Some(&other)), Err("intent"));
        assert_eq!(got, capsule_from(original, capsule.scope, position));
        assert_eq!(
            Capsule::from_receipt(&reassemble(&got).unwrap()).unwrap(),
            got
        );
    }
    assert_eq!(final_positions, (1..=52).collect());
    let straddle_total = (1..=52).filter(|&n| capsule_sectors(n) == 2).count();
    assert!(straddle_total > 0 && straddles == straddle_total);
    let (mut miss_count, mut miss_sectors) = (0, 0);
    let before_miss = meter.capsule_read_sectors;
    for side in [false, true] {
        for name in absent_names() {
            let before = meter.leaf_read_sectors + meter.capsule_read_sectors;
            let pending = resolve(&fin, &gate, side, &name, &mut meter).unwrap();
            assert!(fin.finish(&gate, pending, None).unwrap().is_none());
            miss_sectors += meter.leaf_read_sectors + meter.capsule_read_sectors - before;
            miss_count += 1;
        }
    }
    assert_eq!(miss_count, 76);
    assert_eq!(before_miss, meter.capsule_read_sectors);
    let old_gate = root::Gate::selected(&root51);
    err(open(&ha, &cold, &old_gate, &mut meter), "stale");
    err(
        resolve(&hot, &gate, false, "rq/0036", &mut meter),
        "stale-root",
    );

    let dir_orig = fs::read(cold.join("directory.bin")).unwrap();
    let cap_orig = fs::read(cold.join("capsules.bin")).unwrap();
    let home_orig = fs::read(ha.join("current")).unwrap();
    let mut faults: Vec<&str> = Vec::new();
    let start = (meter.read_bytes(), write_total(&meter));
    crossing_ranges(&cold, &root52, &dir_orig, &capsules, &mut meter);
    faults.push("resealed_overlapping_ranges");
    let (mut tampered, dir_path, caps_path) = (
        home_orig.clone(),
        cold.join("directory.bin"),
        cold.join("capsules.bin"),
    );
    tampered[0] ^= 1;
    restore(&ha.join("current"), &tampered, &mut meter);
    err(open(&ha, &cold, &gate, &mut meter), "stale");
    faults.push("tampered_root");
    restore(&ha.join("current"), &home_orig, &mut meter);

    let mut pg = gate;
    let ph = open(&ha, &cold, &pg, &mut meter).unwrap();
    let pending = resolve(&ph, &pg, false, "rq/0001", &mut meter).unwrap();
    pg.permit(false).unwrap();
    err(resolve(&ph, &pg, false, "rq/0001", &mut meter), "denied");
    assert_eq!(ph.finish(&pg, pending, None), Err("stale"));
    pg.permit(true).unwrap();
    assert_eq!(pg.policy(), 2);
    faults.push("policy_change");

    let page = root52.leaves.iter().find(|d| d.scope == 2).unwrap().page;
    let raw: [u8; LEAF] = dir_orig[page as usize * LEAF..(page as usize + 1) * LEAF]
        .try_into()
        .unwrap();
    let leaf = codec::Leaf::decode(&raw).unwrap();
    let mut omitted = leaf.clone();
    omitted.entries.pop();
    let omitted_raw = omitted.encode().unwrap();
    let mut bad = root52.clone();
    let at = bad.leaves.iter().position(|d| d.page == page).unwrap();
    bad.leaves[at].digest = root::digest(&omitted_raw);
    bad.leaves[at].low = omitted.entries[0].0;
    files::write_fault_page(&cold, page, &omitted_raw, &mut meter).unwrap();
    err(validate(&cold, &bad, &capsules, &mut meter), "omitted");
    faults.push("resealed_omitted_member");
    files::write_fault_page(&cold, page, &raw, &mut meter).unwrap();

    let mut wrong = leaf.clone();
    let (wrong_name, wrong_ordinal) = wrong.entries[0];
    wrong.entries[0].1 = capsules
        .iter()
        .find(|c| c.scope == 2 && c.position != wrong_ordinal)
        .unwrap()
        .position;
    let wrong_raw = wrong.encode().unwrap();
    let mut wrong_root = root52.clone();
    let at = wrong_root
        .leaves
        .iter()
        .position(|d| d.page == page)
        .unwrap();
    wrong_root.leaves[at].digest = root::digest(&wrong_raw);
    files::write_fault_page(&cold, page, &wrong_raw, &mut meter).unwrap();
    let (fa, fb) = (tmp.path().join("fa"), tmp.path().join("fb"));
    fs::create_dir(&fa).unwrap();
    fs::create_dir(&fb).unwrap();
    let mut wg = root::Gate::selected(&wrong_root);
    wg.publish(&wrong_root, &wrong_root, &[&fa, &fb], &mut meter)
        .unwrap();
    let wh = open(&fa, &cold, &wg, &mut meter).unwrap();
    let id = std::str::from_utf8(&wrong_name[9..16]).unwrap();
    err(wh.resolve(&wg, true, id, &mut meter), "wrong-out");
    faults.push("valid_pointer_wrong_outcome");
    files::write_fault_page(&cold, page, &raw, &mut meter).unwrap();

    let cap_offset = 9 * CAPSULE + 20;
    let mut mutated = cap_orig.clone();
    mutated[cap_offset] ^= 1;
    let mut changed = root52.clone();
    changed.seals = root::seals(&mutated);
    files::write_fault_capsule(&cold, 10, cap_orig[cap_offset] ^ 1, &mut meter).unwrap();
    let damaged = &capsules[9];
    let id = std::str::from_utf8(&damaged.name[9..]).unwrap();
    err(
        fin.resolve(&gate, damaged.scope == 2, id, &mut meter),
        "corrupt-caps",
    );
    faults.push("same_size_capsule_damage");
    err(
        validate(&cold, &changed, &capsules, &mut meter),
        "wrong-caps",
    );
    faults.push("resealed_changed_capsule");
    files::write_fault_capsule(&cold, 10, cap_orig[cap_offset], &mut meter).unwrap();

    truncate(&caps_path, cap_orig.len() as u64 - 1, &mut meter);
    err(open(&ha, &cold, &gate, &mut meter), "trunc-caps");
    faults.push("truncated_capsule");
    restore(&caps_path, &cap_orig, &mut meter);
    fs::remove_file(&caps_path).unwrap();
    err(open(&ha, &cold, &gate, &mut meter), "miss-caps");
    faults.push("missing_capsule");
    restore(&caps_path, &cap_orig, &mut meter);
    fs::remove_file(&dir_path).unwrap();
    err(open(&ha, &cold, &gate, &mut meter), "miss-leaf");
    faults.push("missing_directory");
    restore(&dir_path, &dir_orig, &mut meter);
    truncate(&dir_path, dir_orig.len() as u64 - 1, &mut meter);
    err(open(&ha, &cold, &gate, &mut meter), "trunc-leaf");
    faults.push("truncated_directory");
    restore(&dir_path, &dir_orig, &mut meter);

    let (mut corrupt, id) = (raw, std::str::from_utf8(&leaf.entries[0].0[9..16]).unwrap());
    corrupt[20] ^= 1;
    files::write_fault_page(&cold, page, &corrupt, &mut meter).unwrap();
    let ch = open(&ha, &cold, &gate, &mut meter).unwrap();
    err(ch.resolve(&gate, true, id, &mut meter), "corrupt-leaf");
    faults.push("corrupt_leaf");
    files::write_fault_page(&cold, page, &raw, &mut meter).unwrap();

    let held = resolve(&fin, &gate, true, id, &mut meter).unwrap();
    truncate(&caps_path, cap_orig.len() as u64 - 1, &mut meter);
    assert_eq!(fin.finish(&gate, held, None), Err("lost-bytes"));
    faults.push("lost_capsule_before_release");
    restore(&caps_path, &cap_orig, &mut meter);
    let held = resolve(&fin, &gate, false, "rq/0001", &mut meter).unwrap();
    fs::remove_file(&dir_path).unwrap();
    assert_eq!(fin.finish(&gate, held, None), Err("lost-bytes"));
    faults.push("lost_directory_before_release");
    restore(&dir_path, &dir_orig, &mut meter);

    fs::remove_file(hb.join("current")).unwrap();
    assert!(open(&ha, &cold, &gate, &mut meter).is_ok());
    faults.push("one_home_lost");
    fs::remove_file(ha.join("current")).unwrap();
    err(open(&ha, &cold, &gate, &mut meter), "miss-home");
    faults.push("both_homes_lost");

    let (directory_bytes, live_bytes) = (
        dir_orig.len() as u64,
        root52.leaves.len() as u64 * LEAF as u64,
    );
    let padded = (52 * CAPSULE as u64).div_ceil(SECTOR as u64) * SECTOR as u64;
    let meters = json!({"traffic":meter,"total_read":meter.read_bytes(),
        "fault_reads":meter.read_bytes()-start.0,"fault_writes":write_total(&meter)-start.1});
    let roots = [
        root51.encode().len(),
        hot_root.encode().len(),
        root52.encode().len(),
    ];
    let output = json!({
        "schema":"qoredb-reference/slot/v1",
        "protocol_sha256":qoredb_goals::canonical::sha256_hex(include_bytes!("../../../docs/research/slot-protocol.md")),
        "synthetic":true,"hardware_timing":false,"qualification_evidence":false,
        "promotion":false,"deployment_authorized":false,
        "fixture":{"positions":52,"nonwrites":nonwrites,"shared":shared,"payload":fixture::plaintext_logical_bytes(&h),
            "ordinary_retries":ordinary_retries,"initial_exact":exact,"final_exact":final_positions.len(),
            "misses":miss_count,"miss_sectors":miss_sectors,"miss_capsule_sectors":0,"straddled_positions":straddles},
        "codec":[16,codec::ENTRY,LEAF,MAX_ENTRIES,CAPSULE,HOT,3,4],
        "roots":roots,
        "limits":[8,"pos-wrap","ord-wrap","old-owner"],
        "files":[52*CAPSULE,padded,padded-52*CAPSULE as u64,directory_bytes,live_bytes,directory_bytes-live_bytes],
        "meters":meters,
        "faults":faults
    });
    println!("\nQOREDB_SLOT {output}");
}
