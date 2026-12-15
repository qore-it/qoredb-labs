//! A paused binding keeps its index: covered positions still read frames.
use super::super::super::transport::FrameBinding;
use super::super::super::{Host, Result, Run, ensure, history::write};
use super::backfill::Filled;
use super::fixture::{Fixture, fresh};
use super::status::{self, Status};
use crate::bench_server::protocol::{TIER_READ_FRAME, TIER_READ_WHOLE, Tier};
use crate::check_store::tier as evidence;
use crate::check_store::tier_read::PAUSED_HEAD;
use std::path::Path;

pub(super) struct Paused {
    pub external_through: u64,
    pub head: u64,
    pub pending: u64,
    pub indexed_through: u64,
    pub covered_frame: u64,
    pub covered_whole: u64,
    pub uncovered_whole: u64,
    pub uncovered_frame: u64,
    pub files: u64,
}

fn policy() -> Tier {
    Tier {
        interval_ms: 25,
        paused: true,
    }
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, filled: &Filled) -> Result<Paused> {
    // A whole bind serves an already indexed store and extends nothing.
    let (root, dir) = fresh(run, &filled.root, &filled.dir, "tierread-paused-whole")?;
    let server = Host::tiered_read(
        run,
        &root,
        f.store,
        FrameBinding {
            dir: Path::new(&dir),
            policy: policy(),
            mode: TIER_READ_WHOLE,
        },
        "read-paused-whole.log",
    )?;
    let mut peer = server.connect()?;
    let indexed = Status::read(&mut peer)?;
    indexed.bound(f.store, TIER_READ_WHOLE)?;
    ensure(
        indexed.through == evidence::SEALED
            && indexed.ranges == evidence::SEALED_RANGES
            && indexed.proof_bytes == 40 * evidence::SEALED_RANGES + 36 * evidence::SEALED
            && indexed.built_ranges == 0
            && indexed.built_transactions == 0
            && indexed.backfill_bytes == 0
            && indexed.frame_reads == 0
            && !indexed.pending,
        "a whole bind discarded or rebuilt the durable proof index",
    )?;
    let before = Status::read(&mut peer)?;
    let cut = f.history.view.cut(evidence::FIRST);
    let probe = status::point(&cut, "/tierread/a");
    let expected = f.history.expected(&probe)?;
    ensure(
        peer.rpc(probe)? == expected,
        "a whole read on an indexed store differs from replay",
    )?;
    let after = Status::read(&mut peer)?;
    ensure(
        after.frame_reads == 0 && after.whole_reads > before.whole_reads,
        "a whole read on an indexed store used the frame path",
    )?;
    ensure(
        after.through == indexed.through && after.ranges == indexed.ranges,
        "a whole read moved the verified prefix",
    )?;
    server.finish(run)?;

    // Uncovered external positions read whole objects and the index stays empty.
    let (root, dir) = fresh(run, &f.root, &f.dir, "tierread-paused-raw")?;
    let server = Host::tiered_read(
        run,
        &root,
        f.store,
        FrameBinding {
            dir: Path::new(&dir),
            policy: policy(),
            mode: TIER_READ_FRAME,
        },
        "read-paused-raw.log",
    )?;
    let mut peer = server.connect()?;
    let idle = Status::read(&mut peer)?;
    idle.bound(f.store, TIER_READ_FRAME)?;
    ensure(
        idle.external_through == evidence::SEALED
            && idle.through == 0
            && idle.ranges == 0
            && !idle.pending
            && idle.built_ranges == 0,
        "a paused binding indexed an eligible external prefix",
    )?;
    for n in evidence::SEALED + 1..=PAUSED_HEAD {
        write(
            &mut peer,
            f.store,
            &format!("tierread/paused/{n}"),
            "/tierread/paused",
            900 + n as i64,
            &format!("qztierread paused item{n}"),
            n,
        )?;
    }
    let before = Status::read(&mut peer)?;
    let cut = f.history.view.cut(evidence::FIRST);
    let probe = status::point(&cut, "/tierread/a");
    let expected = f.history.expected(&probe)?;
    ensure(
        peer.rpc(probe)? == expected,
        "an uncovered paused point differs from replay",
    )?;
    let after = Status::read(&mut peer)?;
    let uncovered_whole = u64::from(after.whole_reads > before.whole_reads);
    let uncovered_frame = u64::from(after.frame_reads > before.frame_reads);
    ensure(
        uncovered_whole == 1 && uncovered_frame == 0,
        "an uncovered position did not read a whole object",
    )?;
    ensure(
        after.through == 0 && after.ranges == 0 && !after.pending && after.built_transactions == 0,
        "a paused binding advanced its index while serving",
    )?;

    // A hot local position touches no external object at all.
    let cut = f.history.view.cut(PAUSED_HEAD);
    let local_before = Status::read(&mut peer)?;
    let version = peer.rpc(status::point(&cut, "/tierread/paused"))?;
    ensure(
        version["entity"] == "/tierread/paused"
            && version["id"]["transaction"] == serde_json::json!(PAUSED_HEAD)
            && version["operation"]["payload"]
                == serde_json::json!(format!("qztierread paused item{PAUSED_HEAD}")),
        "the hot paused point returned the wrong transaction",
    )?;
    let local_after = Status::read(&mut peer)?;
    ensure(
        local_after.whole_reads == local_before.whole_reads
            && local_after.frame_reads == local_before.frame_reads,
        "a hot local read was counted as an external object read",
    )?;
    ensure(
        local_after.head == PAUSED_HEAD,
        "the paused writes were not acknowledged",
    )?;
    server.finish(run)?;
    ensure(
        super::super::files::inventory(Path::new(&dir))?.count() == evidence::SEALED_RANGES,
        "a paused binding moved or published external files",
    )?;
    let durable = status::durable(run, &root, &dir)?;
    ensure(
        durable.through == 0 && durable.ranges == 0,
        "a paused binding left a durable proof prefix",
    )?;

    // Already indexed positions still read frames on a paused binding.
    let (root, dir) = fresh(run, &filled.root, &filled.dir, "tierread-paused-full")?;
    let server = Host::tiered_read(
        run,
        &root,
        f.store,
        FrameBinding {
            dir: Path::new(&dir),
            policy: policy(),
            mode: TIER_READ_FRAME,
        },
        "read-paused-full.log",
    )?;
    let mut peer = server.connect()?;
    let indexed = Status::read(&mut peer)?;
    indexed.bound(f.store, TIER_READ_FRAME)?;
    ensure(
        indexed.through == evidence::SEALED
            && indexed.ranges == evidence::SEALED_RANGES
            && indexed.external_through == evidence::SEALED
            && !indexed.pending
            && indexed.built_ranges == 0,
        "a paused binding lost or advanced the durable proof index",
    )?;
    let before = Status::read(&mut peer)?;
    let cut = f.history.view.cut(evidence::FIRST);
    let probe = status::point(&cut, "/tierread/a");
    let expected = f.history.expected(&probe)?;
    ensure(
        peer.rpc(probe)? == expected,
        "a covered paused point differs from replay",
    )?;
    let after = Status::read(&mut peer)?;
    let covered_frame = u64::from(after.frame_reads > before.frame_reads);
    let covered_whole = u64::from(after.whole_reads > before.whole_reads);
    ensure(
        covered_frame == 1 && covered_whole == 0,
        "a covered paused read fell back to a whole object",
    )?;
    ensure(
        after.through == evidence::SEALED && after.ranges == evidence::SEALED_RANGES,
        "a paused read moved the verified prefix",
    )?;
    let files = super::super::files::inventory(Path::new(&dir))?.count();
    ensure(
        files == evidence::SEALED_RANGES,
        "a paused read changed the external directory",
    )?;
    server.finish(run)?;
    Ok(Paused {
        external_through: idle.external_through,
        head: local_after.head,
        pending: u64::from(local_after.pending),
        indexed_through: after.through,
        covered_frame,
        covered_whole,
        uncovered_whole,
        uncovered_frame,
        files,
    })
}
