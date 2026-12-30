//! Integrated Inlay trial: shared owner slices, split handles, exact negatives.
macro_rules! need {
    ($cond:expr, $err:expr) => {
        if !($cond) {
            return Err($err);
        }
    };
}
#[path = "inlay/admit.rs"]
mod admit;
#[path = "inlay/checks.rs"]
mod checks;
#[path = "shoal/codec.rs"]
mod codec;
#[path = "shoal/fixture.rs"]
mod data;
#[path = "inlay/disk.rs"]
mod disk;
#[path = "anchors/fixture.rs"]
mod fixture;
#[path = "crossbar/history.rs"]
mod history;
#[path = "inlay/model.rs"]
mod model;
#[path = "inlay/owner.rs"]
mod owner;
#[path = "inlay/split.rs"]
mod split;
#[path = "inlay/store.rs"]
mod store;
#[path = "inlay/tape.rs"]
mod tape;
#[path = "inlay/codec.rs"]
mod wire;
use codec::Capsule;
use disk::{Interrupt, Meter};
use qoredb_goals::canonical::sha256_hex;
use serde_json::json;
use std::collections::BTreeSet;
use std::fs;
use store::Trial;
use wire::{Answer, Handle};
const PLAN: &[u8] = include_bytes!("../../../docs/research/inlay-protocol.md");
fn reopen(old: Trial) -> Trial {
    let mut meter = old.meter;
    let mut next = Trial::open(&old.dir, old.shared, old.gate).unwrap();
    assert_eq!((next.meter.page_reads, next.meter.tape_reads), (0, 0));
    meter.merge(&next.meter);
    next.meter = meter;
    next.oracle = old.oracle;
    next
}
fn flush(trial: &mut Trial, pos: usize, positions: &mut BTreeSet<usize>) {
    trial.flush(Interrupt::None).unwrap();
    positions.insert(pos);
}
fn rewrite_second_target(trial: &Trial, capsule: &Capsule) -> Option<(u64, u64)> {
    let y = u128::from_be_bytes(wire::permute(&capsule.name));
    let width = if trial.manifest.split_at == 0 { 32 } else { 37 };
    let owner = trial
        .manifest
        .find_owner(width, wire::prefix(y, width).ok()?)?;
    if owner.slices.len() != 2 || owner.legacy.is_some() {
        return None;
    }
    let second = usize::from(owner.slices[1].len) + 1;
    let (first, second_page) = (owner.slices[0].page, owner.slices[1].page);
    (second <= wire::SLOTS && owner.total() < wire::MAX_OWNER && first != second_page)
        .then_some((first, second_page))
}
fn co_resident_target(trial: &Trial, capsule: &Capsule) -> Option<(u64, u64)> {
    let y = u128::from_be_bytes(wire::permute(&capsule.name));
    let width = if trial.manifest.split_at == 0 { 32 } else { 37 };
    let prefix = wire::prefix(y, width).ok()?;
    let (_, changed) = rewrite_second_target(trial, capsule)?;
    for other in trial
        .manifest
        .owners
        .iter()
        .filter(|o| !o.slices.is_empty())
    {
        if (other.width, other.prefix) == (width, prefix) {
            continue;
        }
        for s in &other.slices {
            if s.page == changed {
                let mut meter = Meter::default();
                let page = disk::read_page(
                    &trial.dir,
                    &trial.manifest,
                    s.page,
                    &BTreeSet::new(),
                    &mut meter,
                )
                .ok()?;
                return Some((s.page, page.entries.get(usize::from(s.offset))?.ordinal));
            }
        }
    }
    None
}
fn translation_checks(trial: &Trial) -> usize {
    let tape = fs::read(disk::tape_path(&trial.dir)).unwrap();
    for ordinal in 1..=wire::SPLIT_AT {
        let start = (ordinal as usize - 1) * wire::ANSWER;
        let raw: [u8; wire::ANSWER] = tape[start..start + wire::ANSWER].try_into().unwrap();
        let answer = Answer::decode(&raw).unwrap();
        let Handle::Old { prefix, rank } = Handle::decode(&answer.handle, false).unwrap() else {
            panic!("old handle expected");
        };
        let parent = trial
            .manifest
            .owners
            .iter()
            .find(|o| o.width == 32 && o.prefix == u64::from(prefix) && o.legacy.is_some())
            .unwrap();
        let legacy = parent.legacy.as_ref().unwrap();
        let (q, nr) = legacy.old_to_new(rank).unwrap();
        assert_eq!(legacy.new_to_old((q & 31) as u8, nr).unwrap(), rank);
        assert!((nr as usize) < trial.manifest.find_owner(37, q).unwrap().total());
    }
    wire::SPLIT_AT as usize
}
#[test]
fn inlay_file_trial() {
    let mut h = history::build();
    let fixture = data::build(&mut h);
    let (nonwrites, shared_ids, payload) =
        (fixture.nonwrites, fixture.shared_ids, fixture.payload_bytes);
    let ordered = fixture.rows;
    assert_eq!((fixture.exact_retries, fixture.changed_refused), (107, 107));
    let mut domain = [0; 32];
    domain[..16].copy_from_slice(&h.main.store_id.0);
    domain[16..].copy_from_slice(&h.side.branch_id.0);
    checks::control(&ordered);
    assert_eq!(ordered.len(), 107);
    assert!(nonwrites > 0 && shared_ids > 0);
    assert_eq!(ordered[51].name, codec::map_name("rq/0036", false).unwrap());
    let mut transformed = BTreeSet::new();
    let mut parents = BTreeSet::new();
    for (index, cap) in ordered.iter().enumerate() {
        assert_eq!(cap.position, index as u64 + 1);
        let y = wire::permute(&cap.name);
        assert_eq!(wire::unpermute(&y), cap.name);
        assert_ne!(y, cap.name);
        assert_eq!(
            wire::child(u128::from_be_bytes(y)),
            (u128::from_be_bytes(cap.name) & 3) as u8
        );
        parents.insert(wire::prefix(u128::from_be_bytes(y), 32).unwrap());
        assert!(transformed.insert(y));
    }
    assert_eq!((parents.len(), transformed.len()), (2, 107));
    assert_eq!(wire::admit_positions(0, 1, 8), Err("ninth"));
    let tmp = tempfile::tempdir().unwrap();
    let (shared_dir, private_dir) = (tmp.path().join("shared"), tmp.path().join("private"));
    let mut trial = Trial::create(&shared_dir, true, domain).unwrap();
    let mut positions = BTreeSet::new();
    let (mut co_done, mut withhold_done, mut damage_done) = (false, false, false);
    let (mut before_done, mut after_done, mut fenced) = (false, false, false);
    for pos in 1..=3 {
        assert_eq!(trial.append(ordered[pos - 1]).unwrap(), pos as u64);
    }
    checks::compare_all(&mut trial, &ordered, 3);
    assert_eq!(trial.append(ordered[3]).unwrap(), 4);
    flush(&mut trial, 4, &mut positions);
    checks::compare_all(&mut trial, &ordered, 4);
    for pos in 5..=12 {
        assert_eq!(trial.append(ordered[pos - 1]).unwrap(), pos as u64);
    }
    let (epoch, writes) = (
        trial.manifest.epoch,
        (trial.meter.page_writes, trial.meter.selector_writes),
    );
    assert_eq!(trial.append(ordered[12]).err(), Some("front full"));
    assert_eq!(epoch, trial.manifest.epoch);
    assert_eq!(
        writes,
        (trial.meter.page_writes, trial.meter.selector_writes)
    );
    flush(&mut trial, 12, &mut positions);
    checks::compare_all(&mut trial, &ordered, 12);
    let mut old_tape = Vec::new();
    let mut split_errors = Vec::new();
    let mut pos = 13usize;
    while pos <= 107 {
        let cap = ordered[pos - 1];
        if pos == 52 {
            checks::read_only(&mut trial, cap);
            pos += 1;
            continue;
        }
        if pos != 51 && trial.manifest.front.is_empty() {
            if !co_done && let Some((page, co_ordinal)) = co_resident_target(&trial, &cap) {
                let before = fs::read(disk::page_path(&trial.dir, page)).unwrap();
                let co = trial.lookup_ordinal(&trial.reader(), co_ordinal).unwrap();
                trial.append(cap).unwrap();
                flush(&mut trial, pos, &mut positions);
                assert_eq!(before, fs::read(disk::page_path(&trial.dir, page)).unwrap());
                assert!(disk::live_pages(&trial.manifest).contains(&page));
                assert_eq!(
                    trial.lookup_ordinal(&trial.reader(), co_ordinal).unwrap(),
                    co
                );
                checks::compare_all(&mut trial, &ordered, pos);
                co_done = true;
                pos += 1;
                continue;
            }
            if !withhold_done && let Some((first, second)) = rewrite_second_target(&trial, &cap) {
                let y = u128::from_be_bytes(wire::permute(&cap.name));
                let width = if trial.manifest.split_at == 0 { 32 } else { 37 };
                let prefix = wire::prefix(y, width).unwrap();
                let old_owner = trial.manifest.find_owner(width, prefix).cloned().unwrap();
                let old_page = fs::read(disk::page_path(&trial.dir, first)).unwrap();
                trial.append(cap).unwrap();
                trial.withheld = disk::live_pages(&trial.manifest)
                    .into_iter()
                    .filter(|p| *p != second)
                    .collect();
                let reads = trial.meter.withheld_reads;
                let missing = checks::hide(&trial);
                flush(&mut trial, pos, &mut positions);
                assert_eq!(reads, trial.meter.withheld_reads);
                checks::restore(missing);
                trial.withheld.clear();
                assert_eq!(
                    old_owner.slices[0],
                    trial.manifest.find_owner(width, prefix).unwrap().slices[0]
                );
                assert_eq!(
                    old_page,
                    fs::read(disk::page_path(&trial.dir, first)).unwrap()
                );
                checks::compare_all(&mut trial, &ordered, pos);
                withhold_done = true;
                pos += 1;
                continue;
            }
            if !damage_done && let Some((_, second)) = rewrite_second_target(&trial, &cap) {
                trial.append(cap).unwrap();
                let path = disk::page_path(&trial.dir, second);
                let good = fs::read(&path).unwrap();
                let mut bad = good.clone();
                bad[wire::HEADER] ^= 1;
                fs::write(&path, bad).unwrap();
                let epoch = trial.manifest.epoch;
                assert_eq!(trial.flush(Interrupt::None).err(), Some("page digest"));
                assert_eq!(epoch, trial.manifest.epoch);
                fs::write(&path, good).unwrap();
                flush(&mut trial, pos, &mut positions);
                checks::compare_all(&mut trial, &ordered, pos);
                damage_done = true;
                pos += 1;
                continue;
            }
        }
        trial.append(cap).unwrap();
        if pos == 51 {
            flush(&mut trial, 51, &mut positions);
            checks::compare_all(&mut trial, &ordered, 51);
            old_tape = fs::read(disk::tape_path(&trial.dir)).unwrap();
            assert_eq!(old_tape.len(), 51 * wire::ANSWER);
            split_errors = split::challenge(&trial);
            assert_eq!(trial.append(ordered[51]), Err("split required"));
            trial.split().unwrap();
            assert_eq!(trial.manifest.split_at, wire::SPLIT_AT);
            assert_eq!(fs::read(disk::tape_path(&trial.dir)).unwrap(), old_tape);
            assert_eq!(translation_checks(&trial), 51);
            checks::compare_all(&mut trial, &ordered, 51);
            pos += 1;
            continue;
        }
        if trial.manifest.front.len() == wire::FRONT {
            if trial.manifest.split_at > 0 && !before_done {
                assert_eq!(
                    trial.flush(Interrupt::BeforeSelector).err(),
                    Some("interrupted-before-selector")
                );
                checks::staged_faults(&mut trial);
                trial = reopen(trial);
                assert!(trial.meter.abandoned_pages > 0 && trial.meter.abandoned_tape_bytes > 0);
                checks::compare_all(&mut trial, &ordered, pos);
                flush(&mut trial, pos, &mut positions);
                checks::compare_all(&mut trial, &ordered, pos);
                before_done = true;
                pos += 1;
                continue;
            }
            if trial.manifest.split_at > 0 && !after_done {
                let old = trial.reader();
                assert!(trial.lookup_id(&old, &ordered[0].name).unwrap().is_some());
                assert_eq!(
                    trial.flush(Interrupt::AfterSelector).err(),
                    Some("interrupted-after-selector")
                );
                trial = reopen(trial);
                assert_eq!(trial.manifest.through, pos as u64);
                checks::compare_all(&mut trial, &ordered, pos);
                assert_eq!(trial.lookup_id(&old, &ordered[0].name).err(), Some("stale"));
                assert_eq!(trial.lookup_ordinal(&old, 1).err(), Some("stale"));
                positions.insert(pos);
                after_done = true;
                fenced = true;
                pos += 1;
                continue;
            }
            flush(&mut trial, pos, &mut positions);
            checks::compare_all(&mut trial, &ordered, pos);
        }
        pos += 1;
    }
    if !trial.manifest.front.is_empty() {
        let pos = trial.manifest.coverage() as usize;
        flush(&mut trial, pos, &mut positions);
    }
    assert!(co_done && withhold_done && damage_done && before_done && after_done && fenced);
    assert_eq!(
        (trial.manifest.front.len(), trial.manifest.coverage()),
        (0, 107)
    );
    checks::compare_all(&mut trial, &ordered, 107);
    assert_eq!(checks::negatives(&mut trial), 76);
    let quiet = (
        trial.meter.page_writes,
        trial.meter.tape_writes,
        trial.meter.selector_writes,
        trial.manifest.epoch,
    );
    assert_eq!(trial.append(ordered[0]).unwrap(), 1);
    let (mut changed, mut binding) = (ordered[0], ordered[0]);
    changed.intent[0] ^= 1;
    binding.origin[0] ^= 1;
    assert_eq!(trial.append(changed).err(), Some("intent"));
    assert_eq!(trial.append(binding).err(), Some("binding"));
    assert_eq!(
        quiet,
        (
            trial.meter.page_writes,
            trial.meter.tape_writes,
            trial.meter.selector_writes,
            trial.manifest.epoch
        )
    );
    let pair = ordered
        .iter()
        .find_map(|a| {
            ordered
                .iter()
                .find(|b| a.name[9..16] == b.name[9..16] && a.name[0] != b.name[0])
                .map(|b| (*a, *b))
        })
        .expect("branch retry pair");
    let reader = trial.reader();
    assert_ne!(pair.0.name, pair.1.name);
    for cap in [pair.0, pair.1] {
        assert_eq!(trial.lookup_id(&reader, &cap.name).unwrap(), Some(cap));
        assert_eq!(trial.lookup_ordinal(&reader, cap.position).unwrap(), cap);
    }
    trial.permit(false);
    assert_eq!(
        trial.lookup_id(&reader, &ordered[0].name).err(),
        Some("denied")
    );
    trial.permit(true);
    assert_eq!(trial.lookup_id(&reader, &ordered[0].name), Err("stale"));
    checks::stale_owner(&mut trial);
    let tape_error = checks::tape_damage(&trial, ordered[52]);
    assert_eq!(checks::missing_page(&trial).err(), Some("missing-page"));
    let tamper_errors = vec![
        checks::tamper_omission(&trial).unwrap_err(),
        checks::tamper_pointer(&trial).unwrap_err(),
        checks::tamper_overlap(&trial).unwrap_err(),
        checks::tamper_translation(&trial).unwrap_err(),
        checks::tamper_padding(&trial).unwrap_err(),
    ];
    let private = checks::clean_run(&private_dir, domain, false, &positions, &ordered);
    let clean = checks::clean_run(
        &tmp.path().join("clean"),
        domain,
        true,
        &positions,
        &ordered,
    );
    assert_eq!(clean.oracle.rechecks, private.oracle.rechecks);
    assert_eq!(clean.meter.tape_write_bytes, private.meter.tape_write_bytes);
    assert_eq!(
        clean.meter.owner_second_rewritten,
        private.meter.owner_second_rewritten
    );
    assert_eq!(private.manifest.coverage(), 107);
    assert_eq!(
        checks::slice_signature(&trial.manifest),
        checks::slice_signature(&private.manifest)
    );
    trial = reopen(trial);
    checks::compare_all(&mut trial, &ordered, 107);
    assert_eq!(checks::negatives(&mut trial), 76);
    assert!(
        trial.meter.owner_one_kept > 0
            && trial.meter.owner_second_rewritten > 0
            && trial.meter.owner_repartitioned > 0
    );
    let (shared_pages, max_coowners) = checks::sharing(&trial.manifest);
    let (private_pages, _) = checks::sharing(&private.manifest);
    assert!(shared_pages > 0 && private_pages == 0);
    let effective_shared = trial.meter.page_writes - trial.meter.abandoned_pages;
    assert_eq!(effective_shared, clean.meter.page_writes);
    assert!(effective_shared < private.meter.page_writes);
    let (live_pages, dead_slots, padding) = checks::dead_slots(&trial.manifest);
    assert!(dead_slots > 0 && trial.meter.retired_pages > 0 && trial.meter.abandoned_pages > 0);
    let directory_bytes = trial.manifest.encode().len();
    checks::final_state(&mut trial);
    let final_lookup = trial
        .lookup_id(&trial.reader(), &ordered[106].name)
        .unwrap()
        .unwrap();
    assert_eq!(final_lookup, ordered[106]);
    let report = json!({
        "schema": "qoredb-reference/inlay/v1", "protocol_sha256": sha256_hex(PLAN),
        "synthetic": true, "hardware_timing": false, "qualification_evidence": false,
        "promotion": false, "deployment_authorized": false, "payload": payload,
        "capsules": ordered.len(), "nonwrites": nonwrites, "shared_main_side_ids": shared_ids,
        "transformed_ids": transformed.len(), "split_at": wire::SPLIT_AT,
        "front_capacity": wire::FRONT, "negatives": 76,
        "faults":{"withheld_change": withhold_done,
        "damaged_input_refused": damage_done, "co_resident_intact": co_done,
        "interrupted_before_selector": before_done, "interrupted_after_selector": after_done,
        "pending_reader_fenced": fenced, "tamper_refusals": tamper_errors.len(),
        "tamper_errors": tamper_errors,
        "split_errors":split_errors,"tape_damage_on_lookup_and_audit":tape_error,
        "stale_owner_refused":true,"read_only_invalidates_miss":true,
        "resealed_owner_delta_refused":true,"changed_partial_seal_refused":true,"changed_legacy_refused":true},
        "packing":{"shared_pages": shared_pages, "max_coowners": max_coowners,
        "live_pages": live_pages, "dead_slots": dead_slots,"unused_slots":padding,"directory_bytes": directory_bytes,
        "shared_page_writes": trial.meter.page_writes, "shared_effective_page_writes": effective_shared,
        "private_page_writes": private.meter.page_writes, "page_savings": private.meter.page_writes - effective_shared},
        "early_tape_bytes": old_tape.len(),"old_translations":translation_checks(&trial),
        "translation_bytes":trial.manifest.owners.iter().filter_map(|o|o.legacy.as_ref()).map(|l|l.packed.len()).sum::<usize>(),
        "tape_seal_bytes":trial.manifest.tape_seals.len()*32,"work": trial.meter,
        "clean_shared":clean.meter,"private_work":private.meter,
        "oracle":trial.oracle,"clean_oracle":clean.oracle,"private_oracle":private.oracle,
    });
    println!("\nQOREDB_INLAY {}", serde_json::to_string(&report).unwrap());
}

#[test]
fn owner_can_fill_then_refuse_without_poisoning_the_selection() {
    let tmp = tempfile::tempdir().unwrap();
    let mut trial = Trial::create(&tmp.path().join("hot"), true, [9; 32]).unwrap();
    let make = |n: u64| Capsule {
        name: codec::map_name(&format!("zz/{n:03}0"), false).unwrap(),
        position: n,
        scope: 1,
        intent: [n as u8; 32],
        origin: [0; 40],
        events: 0,
        conflict: [0; 5],
    };
    for i in 1..=56 {
        trial.append(make(i)).unwrap();
        if trial.manifest.front.len() == wire::FRONT || i == wire::SPLIT_AT || i == 56 {
            trial.flush(Interrupt::None).unwrap();
        }
        if i == wire::SPLIT_AT {
            trial.split().unwrap();
        }
    }
    let before = trial.gate.selected;
    assert_eq!(trial.append(make(57)), Err("full"));
    assert_eq!(trial.gate.selected, before);
    let mut reopened = reopen(trial);
    for pos in 1..=56 {
        assert_eq!(
            reopened.lookup_ordinal(&reopened.reader(), pos),
            Ok(make(pos))
        );
    }
}
