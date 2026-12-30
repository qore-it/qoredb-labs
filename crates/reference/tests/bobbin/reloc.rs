//! Relocation, staged home slots, lost home and fenced old readers.
use super::base;
use super::checks::{self, open_home, open_home_at};
use super::codec;
use super::install::Trial;
use super::root::{Gate, Link, Meter, Result};
use super::store;
use std::fs;
use std::path::Path;

pub struct Reloc {
    pub tape_before: Link,
    pub relocations: u64,
    pub live_rechecks: u64,
    pub relocation_released: bool,
    pub both_renamed_before_selection: bool,
    pub interrupted_between_homes: bool,
    pub retry_after_failed_publication: bool,
    pub lost_home_reader: bool,
    pub lost_home_update_refused: bool,
}

fn err<T>(result: Result<T>, want: &str) {
    assert_eq!(result.err(), Some(want));
}

pub fn run(
    trial: &mut Trial,
    ordered: &[base::Capsule],
    oracle: &mut Meter,
    tmp: &Path,
) -> Result<Reloc> {
    let a = trial.homes[0].clone();
    let cold = trial.cold.clone();
    // Relocation keeps slots and tape; the old reader fences before cleanup.
    let tape_before = trial.root.tape;
    let region_hit = ordered
        .iter()
        .find(|cap| base::shard(&cap.name) == 0)
        .unwrap()
        .name;
    let old_home = open_home(trial, 0).unwrap();
    let old_pending = old_home
        .resolve_name(&trial.gate, region_hit, &mut trial.meter)
        .unwrap();
    let reloc = trial.plan_relocate(0).unwrap();
    let old_files: Vec<u32> = reloc.superseded.clone();
    trial.publish(&reloc).unwrap();
    err(trial.abandon(&reloc), "unissued plan");
    let mut relocations = 1u64;
    assert!(trial.leases.borrow().deferred_len() > 0);
    assert!(
        old_files
            .iter()
            .any(|f| store::blob_path(&cold, *f).exists())
    );
    err(
        old_pending.finish(&trial.gate, None, &mut trial.meter),
        "stale",
    );
    let relocation_released = trial.leases.borrow().deferred_len() == 0;
    err(
        old_home.resolve_name(&trial.gate, region_hit, &mut trial.meter),
        "stale-root",
    );
    assert_eq!(trial.root.tape, tape_before);
    let mut live_rechecks = checks::replay(trial, ordered, 107, oracle).unwrap();

    // Both inactive slots renamed before trusted selector activation.
    let other = (1..codec::SHARDS)
        .find(|&r| {
            store::read_region(&cold, &trial.root, r, &mut trial.meter, None)
                .unwrap()
                .is_some()
        })
        .unwrap() as u8;
    let plan = trial.plan_relocate(other).unwrap();
    let digest_before = trial.gate.selected_digest();
    let staged = trial
        .gate
        .stage(
            &plan.before,
            &plan.after,
            &[&trial.homes[0], &trial.homes[1]],
            &mut trial.meter,
        )
        .unwrap();
    assert_eq!(trial.gate.selected_digest(), digest_before);
    let still_old = open_home(trial, 0).unwrap();
    assert_eq!(still_old.root(), &plan.before);
    assert_ne!(staged, digest_before);
    trial.publish(&plan).unwrap();
    assert_eq!(trial.gate.selected_digest(), staged);
    err(trial.abandon(&reloc), "unissued plan");
    live_rechecks += checks::replay(trial, ordered, 107, oracle)?;
    relocations += 1;
    let after_activate = open_home(trial, 0).unwrap();
    assert_eq!(after_activate.root(), &plan.after);
    let both_renamed_before_selection = true;

    // Loss of the second home during stage cleans the first inactive slot and retries.
    let third = (0..codec::SHARDS)
        .find(|&r| {
            store::read_region(&cold, &trial.root, r, &mut trial.meter, None)
                .unwrap()
                .is_some()
        })
        .unwrap() as u8;
    let plan = trial.plan_relocate(third).unwrap();
    let inactive = !trial.gate.slot();
    let blocker = Gate::stage_path(&trial.homes[1], inactive);
    fs::write(&blocker, b"occupied").unwrap();
    let before_root = trial.root.clone();
    err(trial.publish(&plan), "stage exists");
    assert_eq!(trial.root, before_root);
    assert!(!Gate::slot_path(&trial.homes[0], inactive).exists());
    fs::remove_file(&blocker).unwrap();
    trial.publish(&plan).unwrap();
    relocations += 1;
    live_rechecks += checks::replay(trial, ordered, 107, oracle)?;
    let interrupted_between_homes = true;
    let retry_after_failed_publication = true;

    // A lost home still leaves the surviving selected root readable.
    let plan = trial.plan_relocate(third).unwrap();
    let lost = tmp.join("a-lost");
    fs::rename(&a, &lost).unwrap();
    err(open_home_at(trial, 0).map(|_| ()), "miss-home");
    let surviving = open_home(trial, 1).unwrap();
    let pending = surviving
        .resolve_name(&trial.gate, ordered[0].name, &mut trial.meter)
        .unwrap();
    assert!(
        pending
            .finish(&trial.gate, None, &mut trial.meter)
            .unwrap()
            .is_some()
    );
    let lost_home_reader = true;
    err(trial.publish(&plan), "miss-home");
    trial.abandon(&plan).unwrap();
    fs::rename(&lost, &a).unwrap();
    let lost_home_update_refused = true;
    Ok(Reloc {
        tape_before,
        relocations,
        live_rechecks,
        relocation_released,
        both_renamed_before_selection,
        interrupted_between_homes,
        retry_after_failed_publication,
        lost_home_reader,
        lost_home_update_refused,
    })
}
