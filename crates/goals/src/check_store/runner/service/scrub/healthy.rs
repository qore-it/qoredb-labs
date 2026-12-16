//! Healthy sweeps over the whole prefix and one tampered shard, both on the
//! sixteen sealed objects of the v20 control.
use super::{
    Control, Fixture, Host, INTERVAL, Phase, RANGES, Result, Run, Status, answers, copy_dir,
    copy_run, ensure, invalid, kept, marks, paused, role_slot, tools,
};
use serde_json::Value;
use std::path::Path;

pub(super) struct Swept {
    pub status: Status,
    pub directory_bytes: u64,
    pub answers: u64,
}

pub(super) struct Repaired {
    pub status: Status,
    pub range: u64,
    pub role: u8,
    pub answers: u64,
}

fn number(value: &Value, field: &str) -> Result<u64> {
    value
        .get(field)
        .and_then(Value::as_u64)
        .ok_or_else(|| invalid(&format!("the tier reply has no {field}")))
}

pub(super) fn healthy(run: &mut Run<'_>, f: &Fixture, control: &Control) -> Result<Swept> {
    let root = copy_run(run, &control.root, "scrub-healthy-store")?;
    let dir = copy_dir(run, &control.dir, "scrub-healthy")?;
    let before = marks(&dir)?;
    let server = Host::scrubbed(
        run,
        &root,
        f.store,
        Path::new(&dir),
        &paused(),
        INTERVAL,
        "scrub-healthy.log",
    )?;
    ensure(
        server.ready().code_scrub_ms == Some(INTERVAL)
            && server.ready().tier_code == Some(true)
            && server.ready().tier.is_some(),
        "readiness did not echo the requested scrub on the coded route",
    )?;
    let mut peer = server.connect()?;
    tools::settled(&mut peer, f.store, "two complete sweeps", |status| {
        status.passes >= 2 && status.verified_through == RANGES && status.verified_ranges == RANGES
    })?;
    let answers = answers(&mut peer, f)?;
    let status = tools::status(&mut peer, f.store)?;
    ensure(
        status.passes >= 2
            && status.phase == Phase::Scanning
            && status.minimum_interval()
            && status.held_group.is_none(),
        "a healthy sweep did not settle on the whole routed prefix",
    )?;
    let after = marks(&dir)?;
    ensure(
        before.len() == after.len() && kept(&before, &after),
        "a healthy sweep rewrote a coded shard",
    )?;
    let tier = peer.tier()?;
    let directory_bytes = number(&tier, "directory_bytes")?;
    ensure(
        status.external_bytes == number(&tier, "file_bytes")?,
        "the scrub byte total is not the attached tier's file bytes",
    )?;
    server.finish(run)?;
    Ok(Swept {
        status,
        directory_bytes,
        answers,
    })
}

pub(super) fn repaired(run: &mut Run<'_>, f: &Fixture, control: &Control) -> Result<Repaired> {
    let root = copy_run(run, &control.root, "scrub-repair-store")?;
    let dir = copy_dir(run, &control.dir, "scrub-repair")?;
    let object = control
        .objects
        .first()
        .ok_or_else(|| invalid("the control routed no object"))?;
    let role = 3u8;
    let slot = role_slot(object, role);
    let target = tools::shard(&dir, object, role);
    let original = std::fs::read(tools::shard(&control.dir, object, role))?;
    ensure(
        std::fs::read(&target)? == original,
        "the copied shard is not the control's role bytes",
    )?;
    tools::corrupt(&target)?;
    let server = Host::scrubbed(
        run,
        &root,
        f.store,
        Path::new(&dir),
        &paused(),
        INTERVAL,
        "scrub-repair.log",
    )?;
    let mut peer = server.connect()?;
    tools::settled(&mut peer, f.store, "the repaired shard", |status| {
        status.passes >= 1 && status.work.members[slot].repaired >= 1
    })?;
    let status = tools::status(&mut peer, f.store)?;
    let member = &status.work.members[slot];
    ensure(
        status.passes >= 1
            && member.damaged == 1
            && member.repaired == 1
            && member.created == 0
            && status.work.pair_rejections == 0,
        "the sweep did not rebuild exactly one tampered shard from its helpers",
    )?;
    ensure(
        std::fs::read(&target)? == original,
        "the sweep restored different bytes than the control's",
    )?;
    let answers = answers(&mut peer, f)?;
    let status = tools::status(&mut peer, f.store)?;
    server.finish(run)?;
    Ok(Repaired {
        status,
        range: 1,
        role,
        answers,
    })
}
