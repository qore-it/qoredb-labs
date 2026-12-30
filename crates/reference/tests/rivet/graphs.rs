//! Replay the model's small graph witnesses using actual archive files.
use super::{
    audit,
    checks::correction_slots,
    codec::Capsule,
    collision::capsule,
    format::{self, Result, need},
    lookup::Home,
    store::Meter,
    trial::Trial,
    verify,
};
use serde_json::{Value, json};
use std::path::Path;

fn push(trial: &mut Trial, rows: &mut Vec<Capsule>, x: u64, y: u64) -> Result<()> {
    let cap = capsule(rows.len() as u64 + 1, 1, x, y);
    trial.append(cap)?;
    rows.push(cap);
    if trial.root.front.len() == format::FRONT {
        trial.settle()?;
    }
    Ok(())
}

fn checkpoint(trial: Trial, rows: &[Capsule], oracle: &mut Meter) -> Result<Trial> {
    let mut trial = trial;
    if !trial.root.front.is_empty() {
        trial.settle()?;
    }
    let trial = trial.reopen()?;
    audit::validate(&trial.cold, &trial.root, rows, oracle)?;
    verify::recheck(&trial.cold, &trial.gate, rows, oracle)?;
    Ok(trial)
}

fn vise(base: &Path, b: u64, spare: bool) -> Result<Value> {
    let mut rows = vec![];
    for mask in [3, 5, 6, 9, 10, 12] {
        let cold = base.join(format!("vise-{b}-{mask}-{spare}"));
        let mut trial = Trial::create(&cold, b as u8, 64)?;
        trial.spare_first = spare;
        let mut caps = vec![];
        let mut oracle = Meter::default();
        for x in 0..4 * b {
            for y in 0..4 * b {
                if x / b == y / b {
                    push(&mut trial, &mut caps, x, 100 + y)?;
                }
            }
        }
        trial = checkpoint(trial, &caps, &mut oracle)?;
        let prefix = caps.len();
        need(
            prefix == 4 * (b * b) as usize && trial.meter.relocations == 0,
            "different prefix",
        )?;
        let address = trial.gate.selected_digest();
        for x in 0..4 * b {
            for y in 0..4 * b {
                if mask & (1 << (x / b)) != 0 && mask & (1 << (y / b)) == 0 {
                    push(&mut trial, &mut caps, x, 100 + y)?;
                }
            }
        }
        trial = checkpoint(trial, &caps, &mut oracle)?;
        need(
            caps.len() == 2 * prefix && trial.root.pages.iter().all(|p| p.count == b as u8),
            "suffix capacity",
        )?;
        let home = Home::open(&cold, &trial.gate, &mut oracle)?;
        let corrections = correction_slots(&cold, &trial.root, &mut oracle)?;
        let mut changed = 0;
        for cap in &caps[..prefix] {
            let hit = home
                .resolve_forward(&trial.gate, 1, &cap.name, &mut oracle)?
                .finish(&trial.gate, &cold, None, &mut oracle)?
                .ok_or("lost prefix")?;
            let moved = mask & (1 << (format::half(&cap.name, 0)? / b)) != 0;
            need(
                hit.tape.side() == 0 && hit.placed.unwrap().side == u8::from(moved),
                "unforced side",
            )?;
            if moved {
                changed += 1;
                need(
                    corrections.contains_key(&format::correction_address(cap.position)?),
                    "unfixed",
                )?;
            }
        }
        assert_eq!(changed * 2, prefix);
        let corrected = corrections
            .keys()
            .filter(|(_, slot)| *slot < prefix)
            .count();
        rows.push((
            address,
            json!({"mask":mask,"forced":changed,"old_corrections":corrected,
            "all_moves":trial.meter.relocations,"correction_writes":trial.meter.correction_writes}),
        ));
    }
    need(
        rows.windows(2).all(|p| p[0].0 == p[1].0),
        "prefix depends on suffix",
    )?;
    let suffixes = rows.into_iter().map(|(_, r)| r).collect::<Vec<_>>();
    Ok(json!({"capacity":b,"spare_first":spare,"same_prefix":true,"suffixes":suffixes}))
}

fn ballast(base: &Path) -> Result<Value> {
    let cold = base.join("ballast");
    let mut trial = Trial::create(&cold, 3, 64)?;
    trial.spare_first = true;
    let mut rows = vec![];
    let mut oracle = Meter::default();
    for x in 0..6 {
        for y in 0..6 {
            push(&mut trial, &mut rows, x, 100 + y)?;
        }
    }
    for x in 6..10 {
        for y in 0..2 {
            push(&mut trial, &mut rows, x, 100 + y)?;
        }
    }
    trial = checkpoint(trial, &rows, &mut oracle)?;
    let writes = trial.meter.page_writes;
    let moved = trial.meter.relocations;
    for x in 6..10 {
        let token = format::Endpoint::new(1, 0, x)?;
        let old = trial.root.page(token).unwrap();
        push(&mut trial, &mut rows, x, 102)?;
        let new = trial.root.page(token).unwrap();
        need(
            old.count == 2 && new.count == 3 && old.link != new.link,
            "forced output",
        )?;
    }
    trial = checkpoint(trial, &rows, &mut oracle)?;
    need(
        trial.meter.page_writes == writes + 4 && trial.meter.relocations == moved,
        "leaf pressure",
    )?;
    Ok(json!({"capacity":3,"core":36,"leaves":4,"arrivals":4,
        "last_page_writes":trial.meter.page_writes-writes,"last_moves":trial.meter.relocations-moved}))
}

pub fn check(base: &Path) -> Result<Value> {
    let mut panels = vec![];
    for b in [1, 2] {
        for spare in [false, true] {
            panels.push(vise(base, b, spare)?);
        }
    }
    Ok(json!({"vise":panels,"ballast":ballast(base)?}))
}
