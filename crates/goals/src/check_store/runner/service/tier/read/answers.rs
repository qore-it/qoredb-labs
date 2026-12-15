//! Covered points, inherited branches, retries and feeds against replay.
use super::super::super::transport::FrameBinding;
use super::super::super::{Host, Result, Run, ensure};
use super::backfill::Filled;
use super::fixture::{Fixture, fresh};
use super::status::{self, Status};
use crate::bench_server::protocol::{TIER_READ_FRAME, Tier};
use crate::check_store::tier as evidence;
use crate::check_store::tier_read::FAST_MS;
use std::path::Path;

pub(super) struct Answers {
    pub covered_points: u64,
    pub covered_matches: u64,
    pub covered_frame_bytes: u64,
    pub covered_whole_reads: u64,
    pub branch_matches: u64,
    pub branch_frame_reads: u64,
    pub branch_whole_reads: u64,
    pub retry_matches: u64,
    pub retry_frame_reads: u64,
    pub retry_whole_reads: u64,
    pub feed_reads: u64,
    pub feed_matches: u64,
    pub feed_frame_reads: u64,
    pub feed_whole: u64,
}

fn delta(after: &Status, before: &Status) -> Result<(u64, u64)> {
    ensure(
        after.frame_reads >= before.frame_reads
            && after.whole_reads >= before.whole_reads
            && after.frame_bytes >= before.frame_bytes
            && after.whole_bytes >= before.whole_bytes
            && after.durable() == before.durable(),
        "frame accounting or coverage rewound",
    )?;
    Ok((
        after.frame_reads - before.frame_reads,
        after.whole_reads - before.whole_reads,
    ))
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, filled: &Filled) -> Result<Answers> {
    let (root, dir) = fresh(run, &filled.root, &filled.dir, "tierread-answers")?;
    let policy = Tier {
        interval_ms: FAST_MS,
        paused: false,
    };
    let server = Host::tiered_read(
        run,
        &root,
        f.store,
        FrameBinding {
            dir: Path::new(&dir),
            policy,
            mode: TIER_READ_FRAME,
        },
        "read-answers.log",
    )?;
    let mut peer = server.connect()?;
    let idle = Status::read(&mut peer)?;
    idle.bound(f.store, TIER_READ_FRAME)?;
    ensure(
        idle.through == evidence::SEALED && idle.ranges == evidence::SEALED_RANGES,
        "the covered copy did not start fully verified",
    )?;

    // A retry of a stored request returns the same receipt from one verified read.
    let before = Status::read(&mut peer)?;
    let receipt = peer.rpc(serde_json::json!({"op":"commit","request":f.history.requests[5]}))?;
    ensure(
        receipt == f.history.receipts[5],
        "a retried acknowledgement differs from the sealed history",
    )?;
    let after = Status::read(&mut peer)?;
    let (retry_frame_reads, retry_whole_reads) = delta(&after, &before)?;
    ensure(
        retry_frame_reads == 1 && retry_whole_reads == 0,
        "a retry did not read exactly its single stored transaction",
    )?;

    // A fork inherits the covered prefix and still reads frames.
    let branch = "tierread-draft";
    let base = f.history.view.cut(evidence::SEALED);
    let fork = peer.rpc(serde_json::json!({"op":"fork","name":branch,"base":base}))?;
    let branch_id = crate::check_store::compare::parse_store_id(&fork["branch_id"])
        .map_err(qoredb_goals::GoalError::Invalid)?;
    let cut = peer.rpc(serde_json::json!({"op":"pin","branch":branch}))?;
    ensure(
        cut["branch"] == serde_json::json!(branch)
            && cut["branch_id"] == serde_json::json!(branch_id)
            && cut["sequence"] == serde_json::json!(evidence::SEALED),
        "the fork did not inherit the sealed cut",
    )?;
    let before = Status::read(&mut peer)?;
    let probe = status::point(&cut, "/tierread/a");
    let expected = f.history.expected(&probe)?;
    ensure(
        peer.rpc(probe)? == expected,
        "an inherited covered point differs from replay",
    )?;
    let after = Status::read(&mut peer)?;
    let (branch_frame_reads, branch_whole_reads) = delta(&after, &before)?;
    ensure(
        branch_frame_reads == 1 && branch_whole_reads == 0,
        "an inherited covered point did not read exactly its stored transaction",
    )?;

    // Every covered point matches replay and none falls back to a whole object.
    let before = Status::read(&mut peer)?;
    let mut covered_points = 0u64;
    for at in [evidence::FIRST, 6, 9, evidence::SEALED] {
        let cut = f.history.view.cut(at);
        for key in ["a", "b", "c"] {
            let probe = status::point(&cut, &format!("/tierread/{key}"));
            let expected = f.history.expected(&probe)?;
            ensure(
                peer.rpc(probe)? == expected,
                &format!("covered point {at}/{key} differs from replay"),
            )?;
            covered_points += 1;
        }
    }
    let after = Status::read(&mut peer)?;
    let (frames, covered_whole_reads) = delta(&after, &before)?;
    let covered_frame_bytes = after.frame_bytes - before.frame_bytes;
    ensure(
        frames == evidence::SEALED
            && covered_frame_bytes == f.inventory.frame_bytes
            && covered_whole_reads == 0
            && after.whole_bytes == before.whole_bytes,
        "covered point cost differs from the stored frames",
    )?;

    // Whole feeds verify full objects and never count frame reads.
    let mut feed_reads = 0u64;
    let mut feed_frame_reads = 0u64;
    let mut feed_whole = 1u64;
    for at in [evidence::FIRST, 6, 9, evidence::SEALED] {
        let cut = f.history.view.cut(at);
        let probe = status::feed(&cut, at.saturating_sub(6));
        let expected = f.history.expected(&probe)?;
        let before = Status::read(&mut peer)?;
        ensure(
            status::page(&mut peer, probe)? == expected,
            &format!("covered feed at {at} differs from replay"),
        )?;
        let after = Status::read(&mut peer)?;
        let (frame, whole) = delta(&after, &before)?;
        ensure(frame == 0, "feed used selective reads")?;
        feed_frame_reads += frame;
        if whole != at.min(6) / evidence::FIRST {
            feed_whole = 0;
        }
        feed_reads += 1;
    }
    ensure(
        feed_frame_reads == 0 && feed_whole == 1,
        "a feed did not verify whole objects",
    )?;
    status::accounting(&mut peer)?;
    server.finish(run)?;
    Ok(Answers {
        covered_points,
        covered_matches: covered_points,
        covered_frame_bytes,
        covered_whole_reads,
        branch_matches: 1,
        branch_frame_reads,
        branch_whole_reads,
        retry_matches: 1,
        retry_frame_reads,
        retry_whole_reads,
        feed_reads,
        feed_matches: feed_reads,
        feed_frame_reads,
        feed_whole,
    })
}
