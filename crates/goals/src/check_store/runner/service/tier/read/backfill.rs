//! Missing proofs are built one object at a time, immediately then at tier spacing.
use super::super::super::transport::FrameBinding;
use super::super::super::{Host, Result, Run, ensure};
use super::fixture::{Fixture, fresh};
use super::status::{self, Status};
use crate::bench_server::protocol::{TIER_READ_FRAME, Tier};
use crate::check_store::tier as evidence;
use crate::check_store::tier_read::{FAST_MS, PARKED_MS};
use std::path::Path;

pub(super) struct Filled {
    pub root: String,
    pub dir: String,
    pub partial: Status,
    pub status: Status,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Filled> {
    let (root, dir) = fresh(run, &f.root, &f.dir, "tierread-backfill")?;
    let parked = Tier {
        interval_ms: PARKED_MS,
        paused: false,
    };
    let server = Host::tiered_read(
        run,
        &root,
        f.store,
        FrameBinding {
            dir: Path::new(&dir),
            policy: parked,
            mode: TIER_READ_FRAME,
        },
        "read-backfill-partial.log",
    )?;
    ensure(
        server.ready().tier_read.as_deref() == Some(TIER_READ_FRAME),
        "readiness did not echo the unpaused frame mode",
    )?;
    let mut peer = server.connect()?;
    let partial = status::first_object(&mut peer, f.store)?;
    ensure(
        partial.through == evidence::FIRST
            && partial.ranges == 1
            && partial.proof_bytes == 40 + 36 * evidence::FIRST
            && partial.pending
            && partial.built_ranges == 1
            && partial.built_transactions == evidence::FIRST
            && partial.backfill_bytes == f.inventory.sizes[0].1
            && partial.whole_bytes == partial.backfill_bytes
            && partial.whole_reads == 1
            && partial.frame_reads == 0,
        "the first proof object was not built immediately or the next one did not park",
    )?;
    // Kill during the spacing gap: the verified prefix must survive recovery.
    drop(peer);
    server.kill_counted(run)?;
    run.cmd(vec![
        "recover".into(),
        root.clone(),
        "--tier-dir".into(),
        dir.clone(),
    ])?;
    let durable = status::durable(run, &root, &dir)?;
    ensure(
        durable == partial.durable(),
        "the partial proof index is not durable",
    )?;

    let fast = Tier {
        interval_ms: FAST_MS,
        paused: false,
    };
    let server = Host::tiered_read(
        run,
        &root,
        f.store,
        FrameBinding {
            dir: Path::new(&dir),
            policy: fast,
            mode: TIER_READ_FRAME,
        },
        "read-backfill-resume.log",
    )?;
    let mut peer = server.connect()?;
    let first = Status::read(&mut peer)?;
    first.bound(f.store, TIER_READ_FRAME)?;
    ensure(
        first.through >= partial.through,
        "the resumed binding lost a durable proof object",
    )?;
    ensure(
        first.through <= evidence::SEALED,
        "the resumed binding rewound or overshot the sealed prefix",
    )?;
    let waited = status::wait(
        &mut peer,
        f.store,
        TIER_READ_FRAME,
        evidence::SEALED,
        evidence::SEALED,
    )?;
    let filled = waited.status;
    ensure(
        filled.through == evidence::SEALED
            && filled.ranges == evidence::SEALED_RANGES
            && filled.proof_bytes == 40 * evidence::SEALED_RANGES + 36 * evidence::SEALED
            && !filled.pending
            && filled.built_ranges == evidence::SEALED_RANGES - 1
            && filled.built_transactions == evidence::SEALED - evidence::FIRST
            && filled.backfill_bytes.checked_add(partial.backfill_bytes)
                == Some(f.inventory.object_bytes)
            && filled.whole_reads == filled.built_ranges
            && filled.frame_reads == 0,
        "catch-up did not build the missing proofs from whole legacy objects",
    )?;
    ensure(
        filled.backfill_bytes == filled.whole_bytes,
        "unexpected reads during backfill",
    )?;

    // A covered point now verifies from the proof index, not the whole object.
    let cut = f.history.view.cut(evidence::SEALED);
    let probe = status::point(&cut, "/tierread/a");
    let expected = f.history.expected(&probe)?;
    ensure(
        peer.rpc(probe)? == expected,
        "a covered point after catch-up differs from replay",
    )?;
    let after = Status::read(&mut peer)?;
    ensure(
        after.durable() == filled.durable()
            && after.frame_reads == 1
            && after.whole_reads == filled.whole_reads,
        "the caught-up prefix moved while a point was served",
    )?;
    server.finish(run)?;
    let durable = status::durable(run, &root, &dir)?;
    ensure(
        durable == filled.durable(),
        "the durable proof index differs from the caught-up accounting",
    )?;
    Ok(Filled {
        root,
        dir,
        partial,
        status: filled,
    })
}
