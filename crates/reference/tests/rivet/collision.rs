//! Controlled arbitrary-128-bit collision trial with small logical page caps.
use super::audit;
use super::checks::correction_slots;
use super::codec::Capsule;
use super::format::{self, Result, need};
use super::lookup::Home;
use super::store::{self, Meter};
use super::trial::Trial;
use super::verify;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

pub fn capsule(position: u64, scope: u8, left: u64, right: u64) -> Capsule {
    let name = format::make_name(left, right);
    let mut intent = [0u8; 32];
    intent[..8].copy_from_slice(&position.to_le_bytes());
    intent[8..16].copy_from_slice(&left.to_le_bytes());
    intent[16..24].copy_from_slice(&right.to_le_bytes());
    Capsule {
        scope,
        name,
        intent,
        origin: [0; 40],
        position,
        events: 0,
        conflict: [0; 5],
    }
}

fn audit_and_verify(
    trial: &mut Trial,
    ordered: &[Capsule],
) -> Result<(audit::Summary, verify::LookupChecks)> {
    let mut oracle = Meter::default();
    let summary = audit::validate(&trial.cold, &trial.root, ordered, &mut oracle)?;
    let lookups = verify::both_orders(&trial.cold, &trial.gate, ordered, &mut trial.meter)?;
    Ok((summary, lookups))
}

fn chain(base: &Path) -> Result<Value> {
    let cold = base.join("chain");
    let mut trial = Trial::create(&cold, 1, 8)?;
    let mut ordered = Vec::new();
    let pairs = [(11u64, 33u64), (22, 33), (11, 44), (22, 55)];
    let mut oracle = Meter::default();
    let mut rechecks = 0;
    let mut snapshot = correction_slots(&cold, &trial.root, &mut oracle)?;
    for (i, (left, right)) in pairs.into_iter().enumerate() {
        let cap = capsule(i as u64 + 1, 1, left, right);
        trial.append(cap)?;
        ordered.push(cap);
        let after = correction_slots(&cold, &trial.root, &mut oracle)?;
        need(
            snapshot
                .iter()
                .all(|(key, half)| after.get(key) == Some(half)),
            "correction immutable",
        )?;
        snapshot = after;
        rechecks += verify::recheck(&cold, &trial.gate, &ordered, &mut oracle)?;
    }
    need(
        trial.meter.relocations == 4
            && trial.meter.back_moves == 1
            && trial.meter.repeated_moves == 1,
        "chain not exercised",
    )?;
    let scope2 = capsule(5, 2, 11, 33);
    trial.append(scope2)?;
    ordered.push(scope2);
    let first = Home::open(&cold, &trial.gate, &mut trial.meter)?;
    let a = first
        .resolve_forward(&trial.gate, 1, &ordered[0].name, &mut trial.meter)?
        .finish(
            &trial.gate,
            &cold,
            Some(&ordered[0].intent_hex()),
            &mut trial.meter,
        )?
        .ok_or("scope1 missing")?;
    let b = first
        .resolve_forward(&trial.gate, 2, &ordered[4].name, &mut trial.meter)?
        .finish(
            &trial.gate,
            &cold,
            Some(&ordered[4].intent_hex()),
            &mut trial.meter,
        )?
        .ok_or("scope2 missing")?;
    need(
        a.position == 1 && b.position == 5 && a.scope == 1 && b.scope == 2,
        "cross scope",
    )?;
    let (summary, lookups) = audit_and_verify(&mut trial, &ordered)?;
    Ok(json!({
        "capsules": ordered.len(),
        "relocations": trial.meter.relocations,
        "first_moves": trial.meter.first_moves,
        "repeated_moves": trial.meter.repeated_moves,
        "back_moves": trial.meter.back_moves,
        "corrections": summary.correction_entries,
        "correction_slots_preserved": true,
        "cross_scope_same_name": true,
        "rechecks":rechecks,
        "lookups": lookups,
    }))
}

fn saturated(base: &Path) -> Result<Value> {
    let cold = base.join("saturated");
    let mut trial = Trial::create(&cold, 1, 8)?;
    let pairs = [(1u64, 1u64), (2, 1), (2, 2), (3, 2), (3, 3), (1, 3)];
    let mut ordered = Vec::new();
    for (i, (left, right)) in pairs.into_iter().enumerate() {
        let cap = capsule(i as u64 + 1, 1, left, right);
        trial.append(cap)?;
        ordered.push(cap);
    }
    let before = trial.root.clone();
    let writes = (trial.meter.blob_writes, trial.meter.home_write);
    let blocked = capsule(7, 1, 2, 3);
    let home = Home::open(&cold, &trial.gate, &mut trial.meter)?;
    let mut misses = Meter::default();
    let miss = home.resolve_forward(&trial.gate, 1, &blocked.name, &mut misses)?;
    need(
        misses.page_reads == 2 && misses.tape_reads == 0 && misses.correction_reads == 0,
        "two endpoints",
    )?;
    let second = trial
        .root
        .page(format::endpoint(1, 1, &blocked.name)?)
        .ok_or("missing endpoint")?;
    let path = store::blob_path(&cold, second.link.file);
    let away = path.with_extension("away");
    fs::rename(&path, &away).map_err(|_| "withhold")?;
    need(
        miss.finish(&trial.gate, &cold, None, &mut misses) == Err("lost-bytes"),
        "stale miss",
    )?;
    need(
        trial.append(blocked) == Err("miss-blob"),
        "missing is not absent",
    )?;
    fs::rename(away, path).map_err(|_| "return")?;
    let error = trial.append(blocked).err();
    need(error == Some("infeasible"), "saturated refusal")?;
    need(trial.root == before, "forget root")?;
    need(
        writes == (trial.meter.blob_writes, trial.meter.home_write),
        "forget write",
    )?;
    let (summary, lookups) = audit_and_verify(&mut trial, &ordered)?;
    let mut right = capsule(7, 1, 2, u64::MAX);
    right.conflict = [2, 255, 11, 6, 9];
    trial.append(right)?;
    ordered.push(right);
    let chosen = trial.root.front.last().unwrap().tape;
    need(
        chosen.side() == 1 && chosen.chosen == u64::MAX && chosen.base_conflict() == right.conflict,
        "side bit",
    )?;
    let zero = capsule(8, 1, u64::MAX, 0);
    trial.append(zero)?;
    ordered.push(zero);
    trial.settle()?;
    let wide = verify::recheck(&cold, &trial.gate, &ordered, &mut Meter::default())?;
    Ok(json!({
        "capsules": summary.entries,
        "high_bit_rechecks":wide,"assigned_right":true,
        "both_endpoints_missing_second_refused":true,
        "infeasible_refused": true,
        "no_forget": true,
        "relocations": trial.meter.relocations,
        "back_moves": trial.meter.back_moves,
        "corrections": summary.correction_entries,
        "lookups": lookups,
    }))
}

fn reserve_pair(base: &Path, budget: u16) -> Result<Value> {
    let cold = base.join(format!("reserve-{budget}"));
    let mut trial = Trial::create(&cold, 1, budget)?;
    let pairs = [
        (101u64, 201u64),
        (102, 202),
        (102, 203),
        (103, 201),
        (103, 204),
    ];
    let mut ordered = Vec::new();
    for (i, (left, right)) in pairs.into_iter().enumerate() {
        let cap = capsule(i as u64 + 1, 1, left, right);
        trial.append(cap)?;
        ordered.push(cap);
    }
    let before = trial.root.clone();
    let writes = (trial.meter.blob_writes, trial.meter.home_write);
    let want = capsule(6, 1, 101, 202);
    if budget == 1 {
        let error = trial.append(want).err();
        need(error == Some("augment budget"), "reserve refusal")?;
        need(trial.root == before, "reserve forget")?;
        need(
            writes == (trial.meter.blob_writes, trial.meter.home_write),
            "reserve write",
        )?;
        let (summary, lookups) = audit_and_verify(&mut trial, &ordered)?;
        Ok(json!({
            "budget": budget,
            "refused": true,
            "no_forget": true,
            "capsules": ordered.len(),
            "relocations": trial.meter.relocations,
            "corrections": summary.correction_entries,
            "lookups": lookups,
        }))
    } else {
        let error = trial.append(want);
        need(error == Ok(6), "reserve success")?;
        ordered.push(want);
        let (summary, lookups) = audit_and_verify(&mut trial, &ordered)?;
        Ok(json!({
            "budget": budget,
            "refused": false,
            "capsules": ordered.len(),
            "relocations": trial.meter.relocations,
            "repeated_moves": trial.meter.repeated_moves,
            "back_moves": trial.meter.back_moves,
            "corrections": summary.correction_entries,
            "lookups": lookups,
        }))
    }
}

pub fn run(base: &Path) -> Result<Value> {
    Ok(json!({
        "page_cap": 1,
        "chain": chain(base)?,
        "saturated": saturated(base)?,
        "reserve_budget_1": reserve_pair(base, 1)?,
        "reserve_budget_2": reserve_pair(base, 2)?,
    }))
}
