//! Replay, tamper and forged-candidate refusals around the file trial.
use super::api;
use super::base;
use super::codec::{self, MAX_REGION_MEMBERS};
use super::install::{Plan, Trial};
use super::root::{IDENTITY_HEIGHT, Meter, RegionDesc, Result, Root, TAPE_HEIGHT};
use super::store::{self, BlobKind};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub use super::forge::{forge_flush_rejections, read_desc_public};

pub fn limits(trial: &mut Trial, ordered: &[base::Capsule]) -> Result<()> {
    let mut next = ordered[0];
    next.position = trial.root.coverage()? + 1;
    next.name = (0..100)
        .map(|i| base::map_name(&format!("yy/{i:04}"), next.scope == 2).unwrap())
        .find(|name| base::shard(name) == base::HOT)
        .unwrap();
    let before = trial.meter.blob_writes;
    assert_eq!(trial.append(next), Err("region full"));
    assert_eq!(before, trial.meter.blob_writes);
    let home = open_home(trial, 0)?;
    let mut lease = vec![];
    for pos in 1..=8 {
        lease.push(home.ordinal(&trial.gate, pos, &mut trial.meter)?);
    }
    assert_eq!(
        home.ordinal(&trial.gate, 9, &mut trial.meter).err(),
        Some("reader budget")
    );
    for p in lease {
        p.finish(&trial.gate, None, &mut trial.meter)?;
    }
    // The sixth capsule spans both sectors. Losing only its second
    // sector must block either way of retrieving it.
    let second = store::path_get(
        &trial.cold,
        trial.root.tape,
        TAPE_HEIGHT,
        1,
        &mut trial.meter,
        None,
    )?
    .unwrap();
    let original = trial.store.blob_path(second.file);
    let tmp = trial.cold.join("missing-second");
    fs::rename(&original, &tmp).unwrap();
    assert_eq!(
        home.ordinal(&trial.gate, 6, &mut trial.meter).err(),
        Some("miss-blob")
    );
    assert_eq!(
        home.resolve_name(&trial.gate, ordered[5].name, &mut trial.meter)
            .err(),
        Some("miss-blob")
    );
    fs::rename(tmp, original).unwrap();
    Ok(())
}

pub fn front_loss(trial: &mut Trial, cap: base::Capsule) -> Result<()> {
    let home = open_home(trial, 0)?;
    let read = home.ordinal(&trial.gate, cap.position, &mut trial.meter)?;
    let path = trial.store.blob_path(trial.root.tape.file);
    let backup = trial.cold.join("hidden-tape");
    fs::rename(&path, &backup).unwrap();
    assert_eq!(
        read.finish(&trial.gate, None, &mut trial.meter),
        Err("lost-bytes")
    );
    assert_eq!(trial.append(cap), Err("miss-blob"));
    assert_eq!(trial.flush(), Err("miss-blob"));
    fs::rename(backup, path).unwrap();
    assert!(trial.outstanding.is_empty());
    Ok(())
}

pub fn bad_append(trial: &mut Trial, cap: base::Capsule) -> Result<()> {
    let plan = trial.plan_append(cap)?;
    let mut bad = plan.clone();
    bad.after.identity = plan.after.tape;
    assert_eq!(trial.publish(&bad), Err("wrong predecessor"));
    bad = plan.clone();
    bad.superseded.push(plan.before.identity.file);
    assert_eq!(
        super::plan::check_retirement(&trial.cold, &bad, &mut trial.meter),
        Err("retirement mismatch")
    );
    assert_eq!(trial.publish(&bad), Err("unissued plan"));
    bad = plan.clone();
    bad.created.push(bad.before.identity.file);
    assert_eq!(trial.abandon(&bad), Err("unissued plan"));
    let other = trial.plan_append(cap)?;
    assert_eq!(trial.plan_append(cap).unwrap_err(), "stage budget");
    trial.abandon(&other)?;
    trial.abandon(&plan)?;
    assert_eq!(trial.abandon(&plan), Err("unissued plan"));
    Ok(())
}

pub fn open_from(trial: &Trial, index: usize, m: &mut Meter) -> Result<api::Home> {
    api::open(
        &trial.homes[index],
        &trial.cold,
        &trial.gate,
        trial.leases.clone(),
        m,
    )
}

pub fn open_home(trial: &mut Trial, index: usize) -> Result<api::Home> {
    let home = trial.homes[index].clone();
    let cold = trial.cold.clone();
    let gate = trial.gate.clone();
    let leases = trial.leases.clone();
    api::open(&home, &cold, &gate, leases, &mut trial.meter)
}

pub fn open_home_at(trial: &Trial, index: usize) -> Result<api::Home> {
    let mut meter = Meter::default();
    api::open(
        &trial.homes[index],
        &trial.cold,
        &trial.gate,
        trial.leases.clone(),
        &mut meter,
    )
}

pub fn replay(
    trial: &Trial,
    ordered: &[base::Capsule],
    upto: u64,
    oracle: &mut Meter,
) -> Result<u64> {
    let home = open_from(trial, 0, oracle)?;
    let mut checked = 0u64;
    for ordinal in 1..=upto {
        let expected = &ordered[ordinal as usize - 1];
        let pending = home.resolve_name(&trial.gate, expected.name, oracle)?;
        let forward = pending.finish(&trial.gate, None, oracle)?;
        if forward != Some((ordinal, *expected)) {
            return Err("forward replay");
        }
        let reverse =
            home.ordinal(&trial.gate, ordinal, oracle)?
                .finish(&trial.gate, None, oracle)?;
        if reverse != Some((ordinal, *expected)) {
            return Err("reverse replay");
        }
        checked += 1;
    }
    Ok(checked)
}

pub fn tamper_path_rejections(trial: &mut Trial, plan: &Plan) -> Result<Vec<&'static str>> {
    let mut refused = Vec::new();
    for (label, link) in [
        ("old_path_sealed", plan.before.identity),
        ("new_path_sealed", plan.after.identity),
    ] {
        let path = store::blob_path(&trial.cold, link.file);
        let original = fs::read(&path).map_err(|_| "miss path")?;
        let mut bad = original.clone();
        bad[100] ^= 1;
        fs::write(&path, &bad).map_err(|_| "fault write")?;
        trial.meter.fault_write += bad.len() as u64;
        let cold = trial.cold.clone();
        let result = super::audit::validate_plan(
            &plan.before,
            &plan.after,
            &cold,
            &plan.proof,
            &mut trial.meter,
        );
        fs::write(&path, &original).map_err(|_| "restore path")?;
        if result.err() == Some("bad-seal") {
            refused.push(label);
        } else {
            return Err("path tamper accepted");
        }
    }
    Ok(refused)
}

pub fn forge_handle_redirect(trial: &mut Trial, ordered: &[base::Capsule]) -> Result<&'static str> {
    let sector = store::path_get(
        &trial.cold,
        trial.root.tape,
        TAPE_HEIGHT,
        0,
        &mut trial.meter,
        None,
    )?
    .ok_or("missing tape")?;
    let mut new_bytes =
        store::read_blob(&trial.cold, sector, BlobKind::Tape, &mut trial.meter, None)?;
    let record = &mut new_bytes[..codec::CAPSULE_BYTES];
    let mut original = codec::BobbinCapsule::decode((&*record).try_into().unwrap())?;
    original.slot = ((original.slot as usize + 1) % MAX_REGION_MEMBERS) as u32;
    record.copy_from_slice(&original.encode());
    let link = trial
        .store
        .write_blob(BlobKind::Tape, &new_bytes, &mut trial.meter)?;
    let (tape_root, _, path_created) = store::path_update(
        &mut trial.store,
        trial.root.tape,
        TAPE_HEIGHT,
        0,
        link,
        &mut trial.meter,
    )?;
    let mut created = vec![link.file];
    created.extend(path_created);
    let mut forged = trial.root.clone();
    forged.tape = tape_root;
    let name = ordered[0].name;
    let cold = trial.cold.clone();
    let forward = store::lookup_forward(&cold, &forged, &name, &mut trial.meter, None);
    let reverse = store::lookup_ordinal(&cold, &forged, 1, &mut trial.meter, None);
    for file in created {
        let path = store::blob_path(&cold, file);
        if let Ok(meta) = fs::symlink_metadata(&path)
            && fs::remove_file(&path).is_ok()
        {
            trial.meter.abandoned_files += 1;
            trial.meter.abandoned_bytes += meta.len();
        }
    }
    if forward.is_err() && reverse.is_err() {
        Ok("resealed_handle_redirect")
    } else {
        Err("redirect accepted")
    }
}

pub fn lookup_evidence_faults(
    trial: &mut Trial,
    ordered: &[base::Capsule],
) -> Result<Vec<&'static str>> {
    let mut refused = Vec::new();
    let name = ordered[0].name;
    let region = base::shard(&name);
    let (leaf, desc) =
        store::read_region(&trial.cold, &trial.root, region, &mut trial.meter, None)?
            .ok_or("missing region")?;
    let page = desc.pages[0];
    let tape_leaf = store::path_get(
        &trial.cold,
        trial.root.tape,
        TAPE_HEIGHT,
        0,
        &mut trial.meter,
        None,
    )?
    .ok_or("missing tape")?;
    let cold = trial.cold.clone();
    let mut check = |label: &'static str, file: u32, bad_bytes: bool| -> Result<&'static str> {
        let path = store::blob_path(&cold, file);
        let original = fs::read(&path).map_err(|_| "miss fault blob")?;
        let outcome = if bad_bytes {
            let mut damaged = original.clone();
            damaged[10] ^= 1;
            fs::write(&path, &damaged).map_err(|_| "fault write")?;
            trial.meter.fault_write += 1;
            let r = store::lookup_forward(&cold, &trial.root, &name, &mut trial.meter, None);
            fs::write(&path, &original).map_err(|_| "restore blob")?;
            r
        } else {
            fs::remove_file(&path).map_err(|_| "fault remove")?;
            trial.meter.fault_write += original.len() as u64;
            let r = store::lookup_forward(&cold, &trial.root, &name, &mut trial.meter, None);
            fs::write(&path, &original).map_err(|_| "restore blob")?;
            r
        };
        if outcome.is_err() {
            Ok(label)
        } else {
            Err("missing evidence accepted")
        }
    };
    refused.push(check("lost_region", leaf.file, false)?);
    refused.push(check("bad_region_seal", leaf.file, true)?);
    refused.push(check("lost_page", page.file, false)?);
    refused.push(check("bad_page_seal", page.file, true)?);
    refused.push(check("lost_tape", tape_leaf.file, false)?);
    refused.push(check("bad_tape_seal", tape_leaf.file, true)?);
    if store::lookup_forward(&trial.cold, &trial.root, &name, &mut trial.meter, None)?.is_some() {
        Ok(refused)
    } else {
        Err("restore failed")
    }
}

pub fn expected_bobbin_rows(
    ordered: &[base::Capsule],
) -> Vec<(base::Capsule, codec::BobbinCapsule)> {
    let mut counters = [0u32; codec::SHARDS];
    let mut rows = Vec::with_capacity(ordered.len());
    for cap in ordered {
        let region = base::shard(&cap.name);
        let slot = counters[region];
        let bobbin = codec::BobbinCapsule::from_control(cap, region, slot);
        counters[region] += 1;
        rows.push((*cap, bobbin));
    }
    rows
}

pub fn control_roundtrips(
    rows: &[(base::Capsule, codec::BobbinCapsule)],
    cold: &Path,
    root: &Root,
    m: &mut Meter,
) -> Result<u64> {
    let mut count = 0u64;
    for (i, (old, bobbin)) in rows.iter().enumerate() {
        let old_bytes = old.encode();
        if old_bytes.len() != 104 || base::Capsule::decode(&old_bytes)? != *old {
            return Err("control codec");
        }
        let implicit = codec::Implicit96::from_control(old);
        let implicit_bytes = implicit.encode();
        if implicit_bytes.len() != 96 || codec::Implicit96::decode(&implicit_bytes)? != implicit {
            return Err("implicit mismatch");
        }
        if implicit.to_control(old.position) != *old {
            return Err("implicit position");
        }
        let bobbin_bytes = bobbin.encode();
        if bobbin_bytes.len() != 88 || codec::BobbinCapsule::decode(&bobbin_bytes)? != *bobbin {
            return Err("bobbin codec");
        }
        if bobbin.to_control(old.name, old.position) != *old
            || bobbin.intent_hex() != old.intent_hex()
        {
            return Err("bobbin reverse codec");
        }
        let region = base::shard(&old.name);
        let single = base::Page::new(region, vec![(old.name, old.position)])?;
        if single.find(&old.name) != Some(old.position) {
            return Err("page lookup");
        }
        let stored = store::read_tape(cold, root, i as u64 + 1, m, None)?;
        if stored != *bobbin {
            return Err("stored capsule mismatch");
        }
        count += 1;
    }
    Ok(count)
}

pub fn map_summary(root: &Root, cold: &Path, m: &mut Meter) -> Result<BTreeMap<String, u64>> {
    let mut out = BTreeMap::new();
    let mut leaves = Vec::new();
    super::audit::walk_path(cold, root.identity, IDENTITY_HEIGHT, 0, &mut leaves, m)?;
    for (region, link) in leaves {
        let bytes = store::read_blob(cold, link, BlobKind::Leaf, m, None)?;
        let desc = RegionDesc::decode(&bytes)?;
        out.insert(format!("region{region}_members"), u64::from(desc.members));
        out.insert(format!("region{region}_pages"), desc.pages.len() as u64);
        out.insert(format!("region{region}_map_bytes"), desc.map.len() as u64);
    }
    Ok(out)
}
