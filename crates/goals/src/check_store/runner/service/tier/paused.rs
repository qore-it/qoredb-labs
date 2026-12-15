//! A paused binding reads what exists and moves nothing, even when eligible.
use super::super::history::{Answers, write};
use super::super::{Host, Result, Run, ensure};
use super::fixture::Fixture;
use super::status::Status;
use crate::bench_server::protocol::Tier;
use crate::check_store::tier as evidence;
use std::path::Path;

pub(super) struct Paused {
    pub through: u64,
    pub head: u64,
}

fn policy() -> Tier {
    Tier {
        interval_ms: 25,
        paused: true,
    }
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, answers: &Answers) -> Result<Paused> {
    let paused = policy();
    let server = Host::tiered(
        run,
        &f.paused,
        f.store,
        Path::new(&f.paused_dir),
        &paused,
        "tier-paused.log",
    )?;
    ensure(
        server.ready().tier == Some(paused),
        "readiness did not echo the paused tier policy",
    )?;
    let mut peer = server.connect()?;
    let idle = Status::read(&mut peer)?;
    idle.invariants(f.store, Some(paused))?;
    ensure(
        idle.head == evidence::SEALED
            && idle.sealed_through == evidence::SEALED
            && idle.sealed_partitions == evidence::SEALED_RANGES
            && idle.through == 0
            && idle.partitions == 0
            && !idle.pending
            && idle.moves == 0
            && idle.moved_transactions == 0
            && idle.locator_bytes == 0,
        "a paused binding moved an eligible range",
    )?;
    ensure(
        super::files::inventory(Path::new(&f.paused_dir))?.count() == 0,
        "a paused binding published an external file",
    )?;
    for n in evidence::SEALED + 1..=evidence::PARKED_HEAD {
        write(
            &mut peer,
            f.store,
            &format!("tier-paused/{n}"),
            "/tier/paused",
            900 + n as i64,
            &format!("qztier paused item{n}"),
            n,
        )?;
        let status = Status::read(&mut peer)?;
        ensure(
            status.head == n && status.through == 0 && status.partitions == 0 && !status.pending,
            "a write through a paused binding started placement",
        )?;
    }
    answers.compare(&mut peer, evidence::SEALED)?;
    let stopped = Status::read(&mut peer)?;
    ensure(
        stopped.head == evidence::PARKED_HEAD
            && stopped.through == 0
            && super::files::inventory(Path::new(&f.paused_dir))?.count() == 0,
        "the paused prefix or directory changed",
    )?;
    server.finish(run)?;

    let server = Host::tiered(
        run,
        &f.root,
        f.store,
        Path::new(&f.dir),
        &paused,
        "tier-paused-read.log",
    )?;
    let mut peer = server.connect()?;
    let existing = Status::read(&mut peer)?;
    existing.invariants(f.store, Some(paused))?;
    ensure(
        existing.through == evidence::SEALED
            && existing.partitions == evidence::SEALED_RANGES
            && existing.head == evidence::RESUMED_HEAD
            && existing.locator_bytes == evidence::LOCATOR_BYTES * evidence::SEALED_RANGES
            && existing.moves == 0
            && !existing.pending,
        "a paused binding did not read the existing external prefix",
    )?;
    answers.compare(&mut peer, evidence::RESUMED_HEAD)?;
    ensure(
        super::files::inventory(Path::new(&f.dir))?.count() == evidence::SEALED_RANGES,
        "a paused read changed the external directory",
    )?;
    server.finish(run)?;
    Ok(Paused {
        through: stopped.through,
        head: stopped.head,
    })
}
