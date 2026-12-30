//! Genesis, front, retry, revocation and hot-flow transitions.
use super::base;
use super::checks::{self, open_home};
use super::codec;
use super::install::Trial;
use super::root::{self, Meter, Result};
use super::store;
use std::fs;

pub struct Early {
    pub missing_route_not_absence: bool,
    pub ordinal_overflow_refused: bool,
    pub front_full_refused: bool,
    pub retry_no_write: bool,
    pub changed_intent_refused: bool,
    pub revoked_inflight_refused: bool,
    pub denied_write: bool,
    pub read_only_invalidates_miss: bool,
    pub lost_front_ack_replayed: bool,
    pub front_hit_blob_reads: u64,
    pub unselected_cleaned: bool,
    pub stale_owner_refused: bool,
    pub flushes: u64,
    pub live_rechecks: u64,
}

fn err<T>(result: Result<T>, want: &str) {
    assert_eq!(result.err(), Some(want));
}

pub fn run(
    trial: &mut Trial,
    ordered: &[base::Capsule],
    oracle: &mut Meter,
    initial_root_bytes: usize,
) -> Result<Early> {
    let cold = trial.cold.clone();
    // A proved-empty slot and missing bytes have different answers.
    let genesis = checks::open_from(trial, 0, oracle).unwrap();
    assert_eq!(oracle.startup_read, initial_root_bytes as u64);
    assert_eq!(genesis.coverage().unwrap(), 0);
    assert_eq!(genesis.through(), 0);
    let empty = genesis.resolve_name(&trial.gate, ordered[0].name, oracle)?;
    assert_eq!(empty.finish(&trial.gate, None, oracle)?, None);
    let path = trial.store.blob_path(trial.root.identity.file);
    let hidden = cold.join("hidden-identity");
    fs::rename(&path, &hidden).unwrap();
    err(
        genesis.resolve_name(&trial.gate, ordered[0].name, oracle),
        "miss-blob",
    );
    err(trial.append(ordered[0]), "miss-blob");
    fs::rename(hidden, path).unwrap();
    let missing_route_not_absence = true;

    // Admission boundaries refuse before any allocation.
    assert_eq!(root::admit_positions(0, 0, 8), Ok(8));
    err(root::admit_positions(0, 0, 9), "ninth");
    assert_eq!(
        root::admit_member((codec::MAX_REGION_MEMBERS - 1) as u32),
        Ok(codec::MAX_REGION_MEMBERS as u32)
    );
    err(
        root::admit_member(codec::MAX_REGION_MEMBERS as u32),
        "region full",
    );
    assert_eq!(
        root::admit_total(codec::MAX_TOTAL - 1, 1),
        Ok(codec::MAX_TOTAL)
    );
    err(root::admit_total(codec::MAX_TOTAL, 1), "total overflow");
    err(root::admit_total(u64::MAX, 1), "ordinal overflow");
    let before = trial.meter.blob_writes;
    err(
        store::write_tape(
            &mut trial.store,
            &trial.root,
            4u64.pow(u32::from(root::TAPE_HEIGHT)) * codec::TAPE_SECTOR as u64
                / codec::CAPSULE_BYTES as u64
                + 1,
            codec::BobbinCapsule::from_control(&ordered[0], 0, 0),
            &mut trial.meter,
        ),
        "tape overflow",
    );
    assert_eq!(trial.meter.blob_writes, before);
    let ordinal_overflow_refused = true;

    // First eight fill the bounded front; retry and changed intent do not write.
    let mut live_rechecks = 0;
    for cap in &ordered[..8] {
        trial.append(*cap).unwrap();
        live_rechecks += checks::replay(trial, ordered, cap.position, oracle)?;
    }
    let writes = (
        trial.meter.blob_writes,
        trial.meter.blob_write_bytes,
        trial.meter.home_write,
    );
    err(trial.append(ordered[8]), "front full");
    assert_eq!(
        writes,
        (
            trial.meter.blob_writes,
            trial.meter.blob_write_bytes,
            trial.meter.home_write
        )
    );
    let front_full_refused = true;
    trial.append(ordered[7]).unwrap();
    assert_eq!(
        writes,
        (
            trial.meter.blob_writes,
            trial.meter.blob_write_bytes,
            trial.meter.home_write
        )
    );
    let retry_no_write = true;
    let mut changed = ordered[7];
    changed.intent[0] ^= 1;
    err(trial.append(changed), "intent");
    assert_eq!(
        writes,
        (
            trial.meter.blob_writes,
            trial.meter.blob_write_bytes,
            trial.meter.home_write
        )
    );
    let changed_intent_refused = true;

    // Revocation fences pending decisions and denies writes.
    let home = open_home(trial, 0).unwrap();
    let pending = home
        .resolve_name(&trial.gate, ordered[0].name, &mut trial.meter)
        .unwrap();
    let reverse = home.ordinal(&trial.gate, 1, &mut trial.meter)?;
    trial.gate.permit(false).unwrap();
    err(trial.append(ordered[8]), "denied");
    trial.gate.permit(true).unwrap();
    err(pending.finish(&trial.gate, None, &mut trial.meter), "stale");
    err(reverse.finish(&trial.gate, None, &mut trial.meter), "stale");
    let revoked_inflight_refused = true;
    let denied_write = writes
        == (
            trial.meter.blob_writes,
            trial.meter.blob_write_bytes,
            trial.meter.home_write,
        );
    checks::front_loss(trial, ordered[0])?;
    trial.flush().unwrap();
    live_rechecks += checks::replay(trial, ordered, 8, oracle)?;
    let mut flushes = 1u64;
    checks::bad_append(trial, ordered[8])?;

    let mut index = 8usize;
    while index < 51 {
        let end = (index + 8).min(51);
        for cap in &ordered[index..end] {
            trial.append(*cap).unwrap();
            live_rechecks += checks::replay(trial, ordered, cap.position, oracle)?;
        }
        trial.flush().unwrap();
        live_rechecks += checks::replay(trial, ordered, end as u64, oracle)?;
        flushes += 1;
        index = end;
    }

    // Position 52 is a read-only receipt at unchanged heads: old miss/hit go stale.
    let home = open_home(trial, 0).unwrap();
    let main_name = base::map_name("rq/0036", false).unwrap();
    let old_miss = home
        .resolve_id(&trial.gate, false, "rq/0036", &mut trial.meter)
        .unwrap();
    let old_hit = home
        .resolve_id(&trial.gate, true, "rq/0036", &mut trial.meter)
        .unwrap();
    let cap52 = ordered[51];
    assert_eq!((cap52.events, cap52.conflict), (0, [0; 5]));
    trial.append(cap52).unwrap();
    live_rechecks += checks::replay(trial, ordered, 52, oracle)?;
    err(
        old_miss.finish(&trial.gate, None, &mut trial.meter),
        "stale",
    );
    err(old_hit.finish(&trial.gate, None, &mut trial.meter), "stale");
    err(
        home.resolve_name(&trial.gate, main_name, &mut trial.meter),
        "stale-root",
    );
    let read_only_invalidates_miss = true;
    let fresh = open_home(trial, 0).unwrap();
    let before_reads = trial.meter.blob_reads;
    let pending = fresh
        .resolve_name(&trial.gate, main_name, &mut trial.meter)
        .unwrap();
    let got = pending
        .finish(&trial.gate, None, &mut trial.meter)
        .unwrap()
        .expect("front hit");
    assert_eq!(got, (52, cap52));
    let front_hit_blob_reads = trial.meter.blob_reads - before_reads;
    assert_eq!(front_hit_blob_reads, u64::from(root::TAPE_HEIGHT) + 1);
    let pending = fresh
        .resolve_name(&trial.gate, main_name, &mut trial.meter)
        .unwrap();
    err(
        pending.finish(&trial.gate, Some("00"), &mut trial.meter),
        "intent",
    );
    let writes = (
        trial.meter.blob_writes,
        trial.meter.blob_write_bytes,
        trial.meter.home_write,
    );
    trial.append(cap52).unwrap();
    assert_eq!(
        writes,
        (
            trial.meter.blob_writes,
            trial.meter.blob_write_bytes,
            trial.meter.home_write
        )
    );
    let lost_front_ack_replayed = true;
    trial.flush().unwrap();
    flushes += 1;
    live_rechecks += checks::replay(trial, ordered, 52, oracle).unwrap();

    // A plan overtaken before publication is refused and its stage cleaned.
    trial.append(ordered[52]).unwrap();
    live_rechecks += checks::replay(trial, ordered, 53, oracle)?;
    let plan = trial.stage_flush().unwrap();
    let created = plan.created.clone();
    let abandoned_before = trial.meter.abandoned_files;
    trial.append(ordered[53]).unwrap();
    live_rechecks += checks::replay(trial, ordered, 54, oracle)?;
    err(trial.publish(&plan), "old-owner");
    trial.abandon(&plan).unwrap();
    assert!(
        created
            .iter()
            .all(|file| !store::blob_path(&cold, *file).exists())
    );
    assert!(trial.meter.abandoned_files >= abandoned_before + created.len() as u64);
    assert_eq!(trial.root.coverage().unwrap(), 54);
    trial.flush().unwrap();
    flushes += 1;
    live_rechecks += checks::replay(trial, ordered, 54, oracle)?;
    let unselected_cleaned = true;
    let stale_owner_refused = true;

    index = 54;
    while index < 106 {
        let end = (index + 8).min(106);
        for cap in &ordered[index..end] {
            trial.append(*cap).unwrap();
            live_rechecks += checks::replay(trial, ordered, cap.position, oracle)?;
        }
        trial.flush().unwrap();
        live_rechecks += checks::replay(trial, ordered, end as u64, oracle)?;
        flushes += 1;
        index = end;
    }
    assert_eq!(trial.root.through, 106);
    assert!(trial.root.front.is_empty());
    Ok(Early {
        missing_route_not_absence,
        ordinal_overflow_refused,
        front_full_refused,
        retry_no_write,
        changed_intent_refused,
        revoked_inflight_refused,
        denied_write,
        read_only_invalidates_miss,
        lost_front_ack_replayed,
        front_hit_blob_reads,
        unselected_cleaned,
        stale_owner_refused,
        flushes,
        live_rechecks,
    })
}
