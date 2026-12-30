//! Matched causal policies and adversarial, fully re-sealed staged outputs.
use super::{
    audit,
    codec::Capsule,
    collision::capsule,
    format::{self, Link, Result, need},
    gate::Interrupt,
    plan::Plan,
    store::{self, Meter},
    trial::Trial,
    verify,
};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn arm(cold: &Path, ordered: &[Capsule], spare_first: bool) -> Result<Value> {
    let mut trial = Trial::create(cold, 36, 16)?;
    trial.spare_first = spare_first;
    let mut right = 0;
    for chunk in ordered.chunks(format::FRONT) {
        for &cap in chunk {
            need(trial.append(cap)? == cap.position, "append position")?;
            right += u64::from(trial.root.front.last().unwrap().tape.side());
        }
        trial.settle()?;
    }
    let trial = trial.reopen()?;
    let mut oracle = Meter::default();
    let audit = audit::validate(cold, &trial.root, ordered, &mut oracle)?;
    let mut reads = Meter::default();
    let checks = verify::both_orders(cold, &trial.gate, ordered, &mut reads)?;
    let m = trial.meter;
    need(
        m.abandoned_files == 0 && m.abandoned_home_bytes == 0,
        "clean arm",
    )?;
    let total = m.blob_write_bytes + m.home_write + m.metadata_write_bytes;
    need(
        total == m.home_readback + m.metadata_readback_bytes + m.blob_readback_bytes,
        "readback",
    )?;
    Ok(
        json!({"right_at_issue":right,"written_bytes":total,"work":m,
        "audit":audit,"oracle":oracle,"lookups":checks,"lookup_work":reads}),
    )
}

pub fn matched(base: &Path, ordered: &[Capsule]) -> Result<Value> {
    let left = arm(&base.join("left"), ordered, false)?;
    let spare = arm(&base.join("spare"), ordered, true)?;
    for key in [
        "forward_hits",
        "ordinal_hits",
        "changed_intents_refused",
        "fresh_negatives",
    ] {
        need(
            left["lookups"][key] == spare["lookups"][key],
            "control disagreement",
        )?;
    }
    need(
        left["work"]["first_moves"] == 55
            && spare["right_at_issue"] == 55
            && spare["work"]["relocations"] == 0,
        "fixture contrast",
    )?;
    Ok(json!({"left_first":left,"spare_first":spare}))
}

fn rejected(trial: &mut Trial, plan: &Plan, reason: &str) -> Result<()> {
    let prior = trial.gate.selected_digest();
    let result = trial
        .gate
        .publish(&trial.cold, plan, Interrupt::None, &mut trial.meter);
    assert_eq!(result.err(), Some(reason));
    need(
        prior == trial.gate.selected_digest(),
        "switched on bad proof",
    )?;
    trial.authorize()
}

fn reseal(
    trial: &mut Trial,
    plan: &Plan,
    reason: &str,
    alter: impl FnOnce(&mut Plan, &Path) -> Result<(Link, Vec<u8>)>,
) -> Result<()> {
    let mut bad = plan.clone();
    let (link, raw) = alter(&mut bad, &trial.cold)?;
    let index = bad
        .created
        .iter()
        .position(|e| e.file == link.file)
        .ok_or("not staged")?;
    bad.created[index] = link;
    let path = store::blob_path(&trial.cold, link.file);
    let original = fs::read(&path).map_err(|_| "save")?;
    need(
        raw != original && format::digest(&raw) == link.digest,
        "fault not sealed",
    )?;
    fs::write(&path, raw).map_err(|_| "substitute")?;
    rejected(trial, &bad, reason)?;
    fs::write(path, original).map_err(|_| "restore")
}

pub fn run(cold: &Path) -> Result<Value> {
    let mut trial = Trial::create(cold, 1, 8)?;
    let caps = [
        capsule(1, 1, 11, 33),
        capsule(2, 1, 22, 33),
        capsule(3, 1, 11, 44),
        capsule(4, 1, 22, 55),
    ];
    for &c in &caps[..3] {
        trial.append(c)?;
    }
    let plan = trial.build_append_plan(&caps[3])?;
    let mut bad = plan.clone();
    bad.superseded.pop();
    rejected(&mut trial, &bad, "retirement set")?;
    let mut bad = plan.clone();
    bad.after.pages[0].link = bad.after.tape[0];
    rejected(&mut trial, &bad, "alias")?;
    for (ordinal, reason) in [(2, "changed identity"), (4, "new identity")] {
        reseal(&mut trial, &plan, reason, |bad, path| {
            for desc in &mut bad.after.pages {
                let raw =
                    fs::read(store::blob_path(path, desc.link.file)).map_err(|_| "read page")?;
                let mut entries = format::decode_page(
                    raw.as_slice().try_into().unwrap(),
                    desc.token,
                    desc.count,
                )?;
                if entries[0].ordinal != ordinal {
                    continue;
                }
                entries[0].opposite ^= 1;
                desc.token = format::page_token(desc.owner, &entries)?;
                let bytes = format::encode_page(desc.token, &entries)?;
                desc.link.digest = format::digest(&bytes);
                return Ok((desc.link, bytes.to_vec()));
            }
            Err("missing changed member")
        })?;
    }
    for i in [0, 1] {
        reseal(&mut trial, &plan, "correction delta", |bad, path| {
            let link = &mut bad.after.corrections[0].link;
            let mut bytes =
                fs::read(store::blob_path(path, link.file)).map_err(|_| "read correction")?;
            need(bytes[0] & (1 << i) != 0, "slot unset")?;
            bytes[8 + 8 * i] ^= 1;
            link.digest = format::digest(&bytes);
            Ok((*link, bytes))
        })?;
    }
    for i in [1, 3 * format::TAPE_BYTES + 1] {
        reseal(&mut trial, &plan, "tape delta", |bad, path| {
            let link = &mut bad.after.tape[0];
            let mut bytes = fs::read(store::blob_path(path, link.file)).map_err(|_| "read tape")?;
            bytes[i] ^= 1;
            link.digest = format::digest(&bytes);
            Ok((*link, bytes))
        })?;
    }
    let stale = plan.clone();
    trial.gate.permit(false)?;
    trial.gate.permit(true)?;
    rejected(&mut trial, &stale, "old-owner")?;
    // Discard this issuance rather than relabel the stale proposal.
    trial.discard(plan)?;
    trial.append(caps[3])?;
    let link = trial.root.tape[0];
    let path = store::blob_path(cold, link.file);
    let raw = fs::read(&path).map_err(|_| "backup")?;
    fs::write(&path, []).map_err(|_| "truncate")?;
    need(
        trial.settle() == Err("blob length") && trial.root.front.len() == 4,
        "premature settle",
    )?;
    need(
        trial.append(caps[0]) == Err("blob length"),
        "damaged front retry",
    )?;
    fs::write(&path, raw).map_err(|_| "restore")?;
    trial.settle()?;
    let mut oracle = Meter::default();
    let verified = verify::recheck(cold, &trial.gate, &caps, &mut oracle)?;
    let allocator = cold.join("alloc");
    fs::write(&allocator, link.file.to_le_bytes()).map_err(|_| "rollback allocator")?;
    need(
        trial.reopen().err() == Some("bad alloc") && path.exists(),
        "allocator rollback",
    )?;
    Ok(
        json!({"resealed_page_refusals":2,"resealed_tape_refusals":2,
        "resealed_correction_refusals":2,"retirement_omission":true,"alias":true,
        "policy_change":true,"allocator_rollback":true,"damaged_front_retained":true,
        "recovered_decisions":verified}),
    )
}
