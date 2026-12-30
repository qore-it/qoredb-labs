//! Independent oracle comparisons, negatives and resealed-metadata challenges.
use crate::codec as shoal;
use crate::disk::{self, Meter};
use crate::model::{Legacy, Manifest};
use crate::store::Trial;
use crate::wire::{self, Result, SLOTS};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub fn control(rows: &[shoal::Capsule]) {
    let mut collisions = 0;
    for a in rows {
        let bytes = shoal::Page::new(shoal::shard(&a.name), vec![(a.name, a.position)])
            .unwrap()
            .encode()
            .unwrap();
        assert_eq!(
            shoal::Page::decode(&bytes).unwrap().find(&a.name),
            Some(a.position)
        );
        assert_eq!(shoal::intent_bytes(&a.intent_hex()).unwrap(), a.intent);
        for b in rows
            .iter()
            .filter(|b| b.position < a.position && b.name[9..] == a.name[9..])
        {
            let (x, y) = (
                u128::from_be_bytes(wire::permute(&a.name)),
                u128::from_be_bytes(wire::permute(&b.name)),
            );
            assert_ne!(wire::prefix(x, 37), wire::prefix(y, 37));
            assert_eq!(wire::remainder(x, 37), wire::remainder(y, 37));
            collisions += 1;
        }
    }
    assert_eq!(collisions, 16);
}

pub fn read_only(trial: &mut Trial, cap: shoal::Capsule) {
    let old = trial.reader();
    assert_eq!((cap.events, cap.conflict), (0, [0; 5]));
    assert_eq!(trial.lookup_id(&old, &cap.name), Ok(None));
    let side = shoal::map_name("rq/0036", true).unwrap();
    assert_eq!(trial.lookup_id(&old, &side).unwrap().unwrap().scope, 2);
    let mut stale = Trial::open(&trial.dir, trial.shared, trial.gate.clone()).unwrap();
    trial.append(cap).unwrap();
    assert_eq!(trial.lookup_id(&old, &cap.name), Err("stale"));
    assert_eq!(stale.append(cap), Err("stale selector"));
    let current = trial.reader();
    assert_eq!(trial.lookup_id(&current, &cap.name), Ok(Some(cap)));
    assert_eq!(trial.lookup_ordinal(&current, cap.position), Ok(cap));
    let before = trial.meter.selector_writes;
    assert_eq!(trial.append(cap), Ok(52));
    assert_eq!(before, trial.meter.selector_writes);
}

pub fn stale_owner(trial: &mut Trial) {
    let mut frozen = trial.manifest.clone();
    frozen.owners.pop();
    std::mem::swap(&mut frozen, &mut trial.manifest);
    assert_eq!(trial.flush(disk::Interrupt::None), Err("stale owner"));
    std::mem::swap(&mut frozen, &mut trial.manifest);
    let prior = trial.gate.clone();
    trial.permit(false);
    assert_eq!(Trial::open(&trial.dir, true, prior).err(), Some("denied"));
    assert_eq!(trial.flush(disk::Interrupt::None), Err("denied"));
    assert_eq!(trial.split(), Err("denied"));
    trial.permit(true);
}

pub fn staged_faults(trial: &mut Trial) {
    let tmp = tempfile::tempdir().unwrap();
    clone_dir(&trial.dir, tmp.path()).unwrap();
    let slot = disk::slot_path(tmp.path(), ((trial.manifest.epoch + 1) & 1) as usize);
    let mut proposal = disk::slot_decode(&fs::read(slot).unwrap()).unwrap();
    let verify = |proposed: &Manifest| {
        crate::admit::flush(
            tmp.path(),
            &trial.manifest,
            proposed,
            &BTreeSet::new(),
            &mut Meter::default(),
        )
    };
    assert_eq!(verify(&proposal), Ok(()));
    let mut bad = proposal.clone();
    bad.owners
        .iter_mut()
        .find_map(|o| o.legacy.as_mut())
        .unwrap()
        .packed[0] ^= 1;
    assert_eq!(verify(&bad), Err("off-path change"));
    let page = disk::live_pages(&proposal)
        .into_iter()
        .find(|&p| p >= trial.manifest.next_page)
        .unwrap();
    let path = disk::page_path(tmp.path(), page);
    let clean = fs::read(&path).unwrap();
    let mut changed = clean.clone();
    changed[wire::HEADER + 11] ^= 1;
    fs::write(&path, &changed).unwrap();
    bad = proposal.clone();
    for s in bad
        .owners
        .iter_mut()
        .flat_map(|o| &mut o.slices)
        .filter(|s| s.page == page)
    {
        s.digest = disk::sha(&changed);
    }
    assert_eq!(verify(&bad), Err("owner delta"));
    fs::write(path, clean).unwrap();
    let path = disk::tape_path(tmp.path());
    let mut tape = fs::read(&path).unwrap();
    let frontier = trial.manifest.through as usize * wire::ANSWER;
    assert!(!frontier.is_multiple_of(wire::PAGE));
    tape[frontier - 1] ^= 1;
    fs::write(path, &tape).unwrap();
    proposal.tape_seals = tape.chunks(wire::PAGE).map(disk::sha).collect();
    assert_eq!(verify(&proposal), Err("tape seal"));
    assert_eq!(trial.flush(disk::Interrupt::None), Err("reopen"));
}

pub fn clean_run(
    dir: &Path,
    domain: [u8; 32],
    shared: bool,
    positions: &BTreeSet<usize>,
    ordered: &[shoal::Capsule],
) -> Trial {
    let mut trial = Trial::create(dir, shared, domain).unwrap();
    for (i, &cap) in ordered.iter().enumerate() {
        let pos = i + 1;
        assert_eq!(trial.append(cap).unwrap(), pos as u64);
        compare_all(&mut trial, ordered, pos);
        if positions.contains(&pos) {
            trial.flush(disk::Interrupt::None).unwrap();
            compare_all(&mut trial, ordered, pos);
        }
        if pos as u64 == wire::SPLIT_AT {
            trial.split().unwrap();
            compare_all(&mut trial, ordered, pos);
        }
    }
    final_state(&mut trial);
    trial
}

pub fn tape_damage(trial: &Trial, cap: shoal::Capsule) -> &'static str {
    let tmp = tempfile::tempdir().unwrap();
    clone_dir(&trial.dir, tmp.path()).unwrap();
    let path = disk::tape_path(tmp.path());
    let mut tape = fs::read(&path).unwrap();
    tape[(cap.position as usize - 1) * wire::ANSWER + 11] ^= 1;
    fs::write(path, &tape).unwrap();
    let mut reopened = Trial::open(tmp.path(), trial.shared, trial.gate.clone()).unwrap();
    let reader = reopened.reader();
    assert_eq!(reopened.lookup_id(&reader, &cap.name), Err("tape seal"));
    assert_eq!(
        reopened.lookup_ordinal(&reader, cap.position),
        Err("tape seal")
    );
    let failure =
        disk::audit(tmp.path(), &reopened.manifest, &tape, &mut Meter::default()).unwrap_err();
    assert_eq!(failure, "tape seal");
    failure
}

pub fn hide(trial: &Trial) -> Vec<(std::path::PathBuf, std::path::PathBuf)> {
    assert!(!trial.withheld.is_empty());
    trial
        .withheld
        .iter()
        .map(|&page| {
            let path = disk::page_path(&trial.dir, page);
            let temp = trial.dir.join(format!("hidden{page}"));
            fs::rename(&path, &temp).unwrap();
            (path, temp)
        })
        .collect()
}
pub fn restore(paths: Vec<(std::path::PathBuf, std::path::PathBuf)>) {
    for (path, temp) in paths {
        fs::rename(temp, path).unwrap();
    }
}

pub fn final_state(trial: &mut Trial) {
    let all = fs::read_dir(trial.dir.join("pages"))
        .unwrap()
        .map(|f| f.unwrap().path())
        .collect::<BTreeSet<_>>();
    let live = disk::live_pages(&trial.manifest);
    let expected = live
        .iter()
        .map(|&p| disk::page_path(&trial.dir, p))
        .collect::<BTreeSet<_>>();
    assert_eq!(all, expected);
    let work = &trial.meter;
    assert_eq!(
        work.page_writes - work.abandoned_pages - work.retired_pages,
        live.len() as u64
    );
    let tape = fs::read(disk::tape_path(&trial.dir)).unwrap();
    assert_eq!(
        work.tape_write_bytes - work.abandoned_tape_bytes,
        tape.len() as u64
    );
    disk::audit(&trial.dir, &trial.manifest, &tape, &mut trial.oracle).unwrap();
}
pub fn compare_all(trial: &mut Trial, oracle: &[shoal::Capsule], upto: usize) {
    std::mem::swap(&mut trial.meter, &mut trial.oracle);
    let reader = trial.reader();
    assert_eq!(trial.manifest.coverage(), upto as u64);
    for cap in &oracle[..upto] {
        trial.meter.rechecks += 1;
        let by_id = trial
            .lookup_id(&reader, &cap.name)
            .unwrap_or_else(|e| panic!("id {}: {e}", cap.position));
        assert_eq!(by_id, Some(*cap), "id binding {}", cap.position);
        assert_eq!(
            trial.lookup_ordinal(&reader, cap.position).unwrap(),
            *cap,
            "ordinal {}",
            cap.position
        );
    }
    std::mem::swap(&mut trial.meter, &mut trial.oracle);
}
pub fn negatives(trial: &mut Trial) -> usize {
    let reader = trial.reader();
    let mut checked = 0;
    let tape_before = trial.meter.tape_reads;
    for n in 0..38 {
        for side in [false, true] {
            let id = shoal::map_name(&format!("nb/{n:04}"), side).unwrap();
            let pages = trial.meter.page_reads;
            assert_eq!(
                trial.lookup_id(&reader, &id).unwrap(),
                None,
                "negative {n} {side}"
            );
            assert!((1..=2).contains(&(trial.meter.page_reads - pages)));
            checked += 1;
        }
    }
    assert_eq!(trial.meter.tape_reads, tape_before);
    checked
}
pub fn sharing(manifest: &Manifest) -> (u64, u64) {
    let mut pages: BTreeMap<u64, BTreeSet<(u8, u64)>> = BTreeMap::new();
    for o in manifest.owners.iter().filter(|o| !o.slices.is_empty()) {
        for s in &o.slices {
            pages.entry(s.page).or_default().insert((o.width, o.prefix));
        }
    }
    let shared = pages.values().filter(|s| s.len() > 1).count() as u64;
    (
        shared,
        pages.values().map(|s| s.len() as u64).max().unwrap_or(0),
    )
}
pub fn dead_slots(manifest: &Manifest) -> (u64, u64, u64) {
    let pages = disk::live_pages(manifest);
    let padding: usize = pages
        .iter()
        .map(|p| SLOTS - manifest.page_info(*p).unwrap().0)
        .sum();
    let used = pages.len() * SLOTS - padding;
    (
        pages.len() as u64,
        used as u64 - manifest.through,
        padding as u64,
    )
}
pub fn slice_signature(manifest: &Manifest) -> Vec<(u8, u64, Vec<u8>)> {
    manifest
        .owners
        .iter()
        .map(|o| (o.width, o.prefix, o.slices.iter().map(|s| s.len).collect()))
        .collect()
}
pub fn clone_dir(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst.join("pages")).map_err(|_| "clone pages")?;
    for name in ["slot0", "slot1", "current", "alloc", "tape.bin"] {
        if src.join(name).exists() {
            fs::copy(src.join(name), dst.join(name)).map_err(|_| "clone file")?;
        }
    }
    for entry in fs::read_dir(src.join("pages")).map_err(|_| "clone pages")? {
        let entry = entry.map_err(|_| "clone page")?;
        fs::copy(entry.path(), dst.join("pages").join(entry.file_name()))
            .map_err(|_| "clone page")?;
    }
    Ok(())
}
pub fn tamper(
    trial: &Trial,
    mutate: impl FnOnce(&mut Manifest),
) -> std::result::Result<(), &'static str> {
    let tmp = tempfile::tempdir().unwrap();
    clone_dir(&trial.dir, tmp.path())?;
    let mut manifest = trial.manifest.clone();
    mutate(&mut manifest);
    let mut meter = Meter::default();
    disk::write_slot(
        tmp.path(),
        (manifest.epoch as usize) & 1,
        &manifest,
        &mut meter,
    )?;
    let tape = fs::read(disk::tape_path(tmp.path())).unwrap();
    assert_eq!(
        Trial::open(tmp.path(), trial.shared, trial.gate.clone()).err(),
        Some("stale slot")
    );
    disk::audit(tmp.path(), &manifest, &tape, &mut meter)
}
pub fn tamper_omission(trial: &Trial) -> std::result::Result<(), &'static str> {
    tamper(trial, |m| {
        m.owners.pop().unwrap();
    })
}
pub fn tamper_pointer(trial: &Trial) -> std::result::Result<(), &'static str> {
    tamper(trial, |m| {
        let owner = m.owners.iter_mut().find(|o| !o.slices.is_empty()).unwrap();
        owner.slices[0].page = m.next_page + 3;
    })
}
pub fn tamper_overlap(trial: &Trial) -> std::result::Result<(), &'static str> {
    tamper(trial, |m| {
        let owner = m
            .owners
            .iter_mut()
            .find(|o| o.width == 37 && o.slices.len() == 1 && o.total() <= SLOTS)
            .expect("one-slice owner");
        let duplicate = owner.slices[0].clone();
        owner.slices.push(duplicate);
    })
}
pub fn tamper_translation(trial: &Trial) -> std::result::Result<(), &'static str> {
    tamper(trial, |m| {
        let owner = m.owners.iter_mut().find(|o| o.legacy.is_some()).unwrap();
        let legacy = owner.legacy.as_mut().unwrap();
        let mut ids = legacy.ids().unwrap();
        ids[0] ^= 1;
        *legacy = Legacy::new(legacy.parent, &ids).unwrap();
    })
}
pub fn tamper_padding(trial: &Trial) -> std::result::Result<(), &'static str> {
    let tmp = tempfile::tempdir().unwrap();
    clone_dir(&trial.dir, tmp.path())?;
    let mut manifest = trial.manifest.clone();
    let (page, used) = disk::live_pages(&manifest)
        .into_iter()
        .find_map(|p| {
            let (used, _) = manifest.page_info(p).ok()?;
            (used < SLOTS).then_some((p, used))
        })
        .ok_or("no partial page")?;
    let path = disk::page_path(tmp.path(), page);
    let mut raw = fs::read(&path).map_err(|_| "padding read")?;
    raw[wire::HEADER + used * wire::SLOT] = 1;
    fs::write(&path, &raw).map_err(|_| "padding write")?;
    let digest = disk::sha(&raw);
    for s in manifest.owners.iter_mut().flat_map(|o| &mut o.slices) {
        if s.page == page {
            s.digest = digest;
        }
    }
    let mut meter = Meter::default();
    disk::write_slot(
        tmp.path(),
        (manifest.epoch as usize) & 1,
        &manifest,
        &mut meter,
    )?;
    let tape = fs::read(disk::tape_path(tmp.path())).unwrap();
    disk::audit(tmp.path(), &manifest, &tape, &mut meter)
}
pub fn missing_page(trial: &Trial) -> std::result::Result<(), &'static str> {
    let tmp = tempfile::tempdir().unwrap();
    clone_dir(&trial.dir, tmp.path())?;
    let id = shoal::map_name("nb/0001", false)?;
    let key = u128::from_be_bytes(wire::permute(&id));
    let page = trial
        .manifest
        .find_owner(37, wire::prefix(key, 37)?)
        .unwrap()
        .slices[0]
        .page;
    fs::remove_file(disk::page_path(tmp.path(), page)).map_err(|_| "remove page")?;
    let mut reopened = Trial::open(tmp.path(), trial.shared, trial.gate.clone())?;
    reopened.lookup_id(&reopened.reader(), &id).map(|_| ())
}
