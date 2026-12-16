//! External placement of already sealed ranges into a supplied directory.
mod answers;
mod audit;
mod fallback;
mod files;
pub(super) use files::duplicate;
mod fixture;
mod movement;
mod paused;
mod portable;
mod read;
mod recovery;
mod status;

pub(in crate::check_store) use read::{
    CHECKS as TIER_READ_CHECKS, CODE_CHECKS, DONOR_CHECKS, MIRROR_CHECKS, POOL_CHECKS,
    TIER_CACHE_CHECKS,
};

pub(in crate::check_store) const TIER_CHECKS: &[&str] = &[
    "tier.admission",
    "tier.threshold",
    "tier.movement",
    "tier.recovery",
    "tier.answers",
    "tier.paused",
    "tier.portable",
    "tier.fallback",
    "tier.audit",
];

use super::{Host, Result, Run, check, ensure};
use crate::bench_server::protocol::Tier;
use crate::check_store::tier as evidence;
use fixture::Fixture;
use serde_json::json;
use std::path::Path;

fn paused_policy() -> Tier {
    Tier {
        interval_ms: 25,
        paused: true,
    }
}

fn admission(run: &mut Run<'_>) -> Result<Fixture> {
    let f = Fixture::create(run)?;
    let policy = paused_policy();
    let server = Host::tiered(
        run,
        &f.paused,
        f.store,
        Path::new(&f.paused_dir),
        &policy,
        "tier-admission.log",
    )?;
    ensure(
        server.ready().tier == Some(policy),
        "readiness did not echo the paused tier object",
    )?;
    let mut peer = server.connect()?;
    let idle = status::Status::read(&mut peer)?;
    idle.invariants(f.store, Some(policy))?;
    ensure(
        idle.head == evidence::SEALED
            && idle.sealed_through == evidence::SEALED
            && idle.sealed_partitions == evidence::SEALED_RANGES
            && idle.through == 0
            && idle.partitions == 0
            && !idle.pending
            && idle.locator_bytes == 0
            && idle.moves == 0,
        "a paused binding on a sealed store did not start local",
    )?;
    ensure(
        files::inventory(Path::new(&f.paused_dir))?.count() == 0,
        "a fresh external directory is not empty",
    )?;
    server.finish(run)?;
    let durable = status::durable(run, &f.paused, Some(&f.paused_dir))?;
    ensure(
        durable == idle.durable(),
        "the durable projection differs from the paused accounting",
    )?;

    let server = Host::plain(run, &f.base, f.store, "tier-control.log")?;
    ensure(
        server.ready().tier.is_none(),
        "a service without --tier-dir echoed a tier object",
    )?;
    let mut peer = server.connect()?;
    let control = peer.rpc(json!({"op":"tier"}))?;
    ensure(
        control.get("options") == Some(&serde_json::Value::Null)
            && control["through"] == json!(0)
            && control["partitions"] == json!(0)
            && control["sealed_through"] == json!(evidence::SEALED)
            && control["sealed_partitions"] == json!(evidence::SEALED_RANGES)
            && control["pending"] == json!(false),
        "the single-file control reported external placement",
    )?;
    server.finish(run).map(|()| f)
}

pub(super) fn exercise(r: &mut Run<'_>) -> Result<()> {
    let mut f = check(
        r,
        "tier.admission",
        "readiness echoed the tier object; the untouched control stayed local",
        admission,
    )?;
    let live = check(
        r,
        "tier.threshold",
        "the oldest sealed range moved once and the next batch parked",
        |run| movement::threshold(run, &f),
    )?;
    let live = check(
        r,
        "tier.movement",
        "three live writes were served while the parked prefix stayed fixed",
        |_run| movement::movement(&mut f, live),
    )?;
    let parked = live.parked;
    let resumed = check(
        r,
        "tier.recovery",
        "an unclean kill kept the prefix, then only the missing sealed suffix moved",
        |run| recovery::exercise(run, &mut f, live),
    )?;
    let answers = check(
        r,
        "tier.answers",
        "points, feeds and rankings matched replay and the single-file copy",
        |run| answers::exercise(run, &f, &resumed.status),
    )?;
    let paused = check(
        r,
        "tier.paused",
        "a paused binding read the existing prefix and moved nothing",
        |run| paused::exercise(run, &f, &answers),
    )?;
    let portable = check(
        r,
        "tier.portable",
        "a re-internalized backup restored without any tier directory",
        |run| portable::exercise(run, &f, &resumed, &answers),
    )?;
    let fallback = check(
        r,
        "tier.fallback",
        "missing or changed external bytes refused reads instead of falling back",
        |run| fallback::exercise(run, &f),
    )?;
    let facts = audit::Facts {
        parked: &parked,
        resumed: &resumed,
        paused: &paused,
        portable: &portable,
        fallback,
    };
    let observation = check(
        r,
        "tier.audit",
        "audit, bindings and every routed file were checked on the moved copy",
        |run| audit::exercise(run, &f, &facts),
    )?;
    r.session.tier = Some(observation);
    read::exercise(r)
}
