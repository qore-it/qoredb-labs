//! Checks at live cuts, separate from the offline final audit.
use super::{
    access::Home,
    codec::{Capsule, Id, map_name},
    err,
    files::{Plan, Trial},
    root::{Meter, Root, page_path},
    route::{RegionRoute, Target},
};
use std::fs;

pub fn forged_misroute(trial: &Trial<'_>) -> Root {
    let mut leaves =
        super::access::collect_region_leaves(&trial.root, trial.cold, 0, &mut Meter::default())
            .unwrap();
    let ai = leaves
        .iter()
        .position(|l| matches!(l.target, Target::Recent { .. }) && l.members.len() > 1)
        .unwrap();
    let bi = (0..leaves.len()).find(|&i| i != ai).unwrap();
    let moved = leaves[ai].members.pop().unwrap();
    leaves[bi].members.push(moved);
    let targets: Vec<Target> = leaves.iter().map(|l| l.target.clone()).collect();
    let members: Vec<Vec<Id>> = leaves
        .iter()
        .map(|l| l.members.iter().map(|(name, _)| *name).collect())
        .collect();
    let (route, _) = RegionRoute::compose(0, &targets, &members, true).unwrap();
    let mut after = trial.root.clone();
    *after.regions.iter_mut().find(|r| r.id == 0).unwrap() = route;
    after
}

pub fn replay(trial: &Trial<'_>, ordered: &[Capsule], meter: &mut Meter) -> usize {
    assert_eq!(trial.root.coverage().unwrap(), ordered.len() as u64);
    let home = Home::open(&trial.homes[1], &trial.gate, meter).unwrap();
    for cap in ordered {
        let p = home
            .resolve(&trial.gate, trial.cold, &cap.name, meter)
            .unwrap();
        let got = home
            .finish(&trial.gate, p, Some(&cap.intent_hex()))
            .unwrap();
        assert_eq!(got, Some((cap.position, *cap)));
    }
    ordered.len()
}

pub fn read_only(trial: &mut Trial<'_>, cap: Capsule) {
    assert_eq!(cap.name, map_name("rq/0036", false).unwrap());
    assert_eq!((cap.events, cap.conflict), (0, [0; 5]));
    let cold = trial.cold;
    let [a, b] = trial.homes.clone();
    let home = trial.open(&b).unwrap();
    let other = map_name("rq/0036", true).unwrap();
    let side = home
        .resolve(&trial.gate, cold, &other, &mut trial.meter)
        .unwrap();
    assert_eq!(
        home.finish(&trial.gate, side, None)
            .unwrap()
            .unwrap()
            .1
            .scope,
        2
    );
    let miss = home
        .resolve(&trial.gate, cold, &cap.name, &mut trial.meter)
        .unwrap();

    // Fail after the first rename. Neither home may release the staging slot.
    fs::write(b.join("stage"), b"occupied").unwrap();
    err(trial.append(cap), "stage exists");
    trial.open(&a).unwrap();
    err(
        trial
            .gate
            .check_bytes(&fs::read(trial.gate.path(&a, false)).unwrap()),
        "stale",
    );
    let old = trial.open(&b).unwrap();
    let p = old
        .resolve(&trial.gate, cold, &cap.name, &mut trial.meter)
        .unwrap();
    assert_eq!(old.finish(&trial.gate, p, None).unwrap(), None);
    fs::remove_file(b.join("stage")).unwrap();
    trial.append(cap).unwrap();
    err(home.finish(&trial.gate, miss, None), "stale-root");
    let current = trial.open(&a).unwrap();
    let before = trial.meter;
    let p = current
        .resolve(&trial.gate, cold, &cap.name, &mut trial.meter)
        .unwrap();
    assert_eq!(
        current.finish(&trial.gate, p, None).unwrap(),
        Some((cap.position, cap))
    );
    // Lose the reply, replay through a nonempty front, then try another intent.
    trial.append(cap).unwrap();
    let mut changed = cap;
    changed.intent[0] ^= 1;
    err(trial.append(changed), "intent");
    let mut repeat = cap;
    repeat.position += 1;
    err(trial.append(repeat), "duplicate name");
    assert_eq!(trial.meter.page_read_sectors, before.page_read_sectors);
    assert!(trial.meter.capsule_read_sectors > before.capsule_read_sectors);
    assert_eq!(trial.meter.capsule_write, before.capsule_write);
    assert_eq!(trial.meter.home_write, before.home_write);
}

pub fn front_guard(trial: &mut Trial<'_>) {
    let cap = trial.root.front[0];
    let home = trial.open(&trial.homes[0].clone()).unwrap();
    let p = home
        .resolve(&trial.gate, trial.cold, &cap.name, &mut trial.meter)
        .unwrap();
    let path = trial.cold.join("capsules.bin");
    let tmp = trial.cold.join("withheld");
    fs::rename(&path, &tmp).unwrap();
    err(home.finish(&trial.gate, p, None), "lost-bytes");
    err(trial.append(cap), "miss-caps");
    let mut bad = fs::read(&tmp).unwrap();
    bad[17] ^= 1;
    fs::write(&path, bad).unwrap();
    let abandoned = trial.meter.abandoned_pages;
    err(trial.flush(), "corrupt-caps");
    assert_eq!(trial.meter.abandoned_pages, abandoned + 1);
    err(trial.append(cap), "corrupt-caps");
    fs::rename(tmp, path).unwrap();
    trial.flush().unwrap();
}

pub fn partial_settle(trial: &mut Trial<'_>, batch: &[Id]) {
    let next = u32::from_le_bytes(
        fs::read(trial.cold.join("next"))
            .unwrap()
            .try_into()
            .unwrap(),
    );
    let blocker = page_path(trial.cold, next + 1);
    let before = trial.meter.abandoned_pages;
    fs::write(&blocker, b"occupied").unwrap();
    err(trial.stage_settle(batch), "page exists");
    assert_eq!(trial.meter.abandoned_pages, before + 1);
    assert!(!page_path(trial.cold, next).try_exists().unwrap());
    assert_eq!(fs::read(&blocker).unwrap(), b"occupied");
    fs::remove_file(blocker).unwrap();
}

pub fn staged_both(trial: &mut Trial<'_>, plan: &Plan) {
    let homes = trial.homes.clone();
    let paths = [homes[0].as_path(), homes[1].as_path()];
    super::install::validate_transition(&plan.before, &plan.after, trial.cold, &mut trial.meter)
        .unwrap();
    let staged = trial
        .gate
        .stage(&plan.before, &plan.after, &paths, &mut trial.meter)
        .unwrap();
    assert_ne!(trial.gate.selected_digest(), staged);
    for path in paths {
        let proposed = fs::read(trial.gate.path(path, false)).unwrap();
        err(trial.gate.check_bytes(&proposed), "stale");
        trial.open(path).unwrap();
    }
    trial.gate.check_root(&plan.before).unwrap();
}

pub fn withdraw(trial: &mut Trial<'_>, batch: &[Id]) {
    let home = trial.open(&trial.homes[1].clone()).unwrap();
    let pending = home
        .resolve(&trial.gate, trial.cold, &batch[0], &mut trial.meter)
        .unwrap();
    let old = page_path(trial.cold, trial.root.recent_page(2).unwrap().page);
    let extent = fs::read(trial.cold.join("capsules.bin")).unwrap();
    let writes = trial.meter.capsule_write;
    trial.settle(batch).unwrap();
    assert!(!old.try_exists().unwrap());
    err(home.finish(&trial.gate, pending, None), "stale-root");
    err(trial.stage_settle(batch), "already settled");
    assert_eq!(extent, fs::read(trial.cold.join("capsules.bin")).unwrap());
    assert_eq!(trial.meter.capsule_write, writes);
    let pages = fs::read_dir(trial.cold.join("pages")).unwrap().count();
    assert_eq!(pages, trial.root.recent.len() + trial.root.perm.len());
    assert_eq!(
        pages as u64,
        trial.meter.page_write_sectors - trial.meter.retired_pages - trial.meter.abandoned_pages
    );
}
