//! An unclean kill with a missing sealed suffix, then exact resume.
use super::super::{Host, Result, Run, ensure};
use super::fixture::Fixture;
use super::movement::Live;
use super::status::{self, Durable, Status};
use crate::bench_server::protocol::Tier;
use crate::check_store::tier as evidence;
use serde_json::json;
use std::path::Path;

pub(super) struct Resumed {
    pub durable: Durable,
    pub status: Status,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &mut Fixture, live: Live) -> Result<Resumed> {
    let Live { host, peer, parked } = live;
    drop(peer);
    host.kill_counted(run)?;
    let recovered = run
        .cmd(vec![
            "recover".into(),
            f.root.clone(),
            "--tier-dir".into(),
            f.dir.clone(),
        ])?
        .0;
    let info = recovered
        .get("info")
        .ok_or_else(|| qoredb_goals::GoalError::Invalid("recover printed no info".into()))?;
    ensure(
        info["head"] == json!(evidence::PARKED_HEAD) && info["store_id"] == json!(f.store),
        "recovery lost an acknowledged write or the store identity",
    )?;
    let durable = status::durable(run, &f.root, Some(&f.dir))?;
    ensure(
        durable == parked.durable()
            && durable.head == evidence::PARKED_HEAD
            && durable.sealed_through == evidence::SEALED
            && durable.sealed_partitions == evidence::SEALED_RANGES
            && durable.through == evidence::FIRST
            && durable.partitions == 1
            && durable.locator_bytes == evidence::LOCATOR_BYTES,
        "recovery did not preserve the durable external prefix",
    )?;

    let tier = Tier {
        interval_ms: evidence::FAST_MS,
        paused: false,
    };
    let server = Host::tiered(
        run,
        &f.root,
        f.store,
        Path::new(&f.dir),
        &tier,
        "tier-resume.log",
    )?;
    let mut peer = server.connect()?;
    let resumed = Status::wait(&mut peer, f.store, Some(tier), evidence::SEALED)?;
    ensure(
        resumed.sealed_through == evidence::SEALED
            && resumed.sealed_partitions == evidence::SEALED_RANGES
            && resumed.partitions == evidence::SEALED_RANGES
            && resumed.through == evidence::SEALED
            && resumed.moves == evidence::SEALED_RANGES - 1
            && resumed.moved_transactions == evidence::SEALED - evidence::FIRST
            && resumed.reused_bytes == 0
            && resumed.file_bytes.checked_sub(parked.file_bytes) == Some(resumed.written_bytes)
            && !resumed.pending
            && resumed.directory_bytes == 80 * evidence::SEALED_RANGES + 4 * evidence::SEALED
            && resumed.locator_bytes == evidence::LOCATOR_BYTES * evidence::SEALED_RANGES,
        "resume moved more or less than the missing sealed suffix",
    )?;
    for n in evidence::PARKED_HEAD + 1..=evidence::RESUMED_HEAD {
        f.history.commit(&mut peer, n)?;
        let status = Status::read(&mut peer)?;
        ensure(
            status.head == n
                && status.through == evidence::SEALED
                && status.sealed_through == evidence::SEALED
                && status.moves == evidence::SEALED_RANGES - 1
                && !status.pending,
            "a live write was sealed or placed externally without sealing options",
        )?;
    }
    let final_status = Status::read(&mut peer)?;
    ensure(
        final_status.head == evidence::RESUMED_HEAD
            && final_status.moved_transactions == evidence::SEALED - evidence::FIRST,
        "the live tail changed the externally routed prefix",
    )?;
    server.finish(run)?;
    let durable = status::durable(run, &f.root, Some(&f.dir))?;
    ensure(
        durable == final_status.durable()
            && durable.through == evidence::SEALED
            && durable.head == evidence::RESUMED_HEAD,
        "the final durable prefix differs from the resumed accounting",
    )?;
    Ok(Resumed {
        durable,
        status: final_status,
    })
}
