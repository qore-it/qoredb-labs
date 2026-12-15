//! Ordinary answers, audit and the old read counters stay exact: mirror work
//! is not charged to tier reads, durable proofs or the transient cache.
use super::fixture::{self, REPEAT_MS, no_cap, policy};
use super::{Fixture, FrameBinding, Host, Result, Run, TIER_READ_AUTO, ensure, status};
use crate::bench_server::protocol::TIER_READ_FRAME;
use crate::check_store::{tier as evidence, tier_cache, tier_read};
use serde_json::json;
use std::path::Path;

pub(super) struct Answers {
    pub checks: u64,
    pub matches: u64,
    pub audit_transactions: u64,
    pub audit_events: u64,
    pub controls: u64,
    pub modes: u64,
    pub durable_through: u64,
    pub accounting: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Answers> {
    // Auto mode: the same probes on a protected and an unprotected copy must
    // produce identical answers and identical old read/cache counters.
    let (root, dir, mirror) = fixture::fresh(run, f, "mirror-answers")?;
    let server = Host::mirrored_read(
        run,
        &root,
        f.store,
        FrameBinding {
            dir: Path::new(&dir),
            policy: policy(REPEAT_MS),
            mode: TIER_READ_AUTO,
        },
        Path::new(&mirror),
        no_cap(REPEAT_MS),
        "mirror-answers.log",
    )?;
    let mut peer = server.connect()?;
    fixture::wait_complete(&mut peer, f.store, evidence::SEALED)?;
    let answers = f.history.capture(&mut peer)?;
    let checks = answers.len() as u64;
    let mirrored_reads = status::Status::read(&mut peer)?;
    let mut mirrored_cache = tier_cache::Status::parse(peer.tier_cache()?)?;
    server.finish(run)?;

    let (control_root, control_dir, _) = fixture::fresh(run, f, "mirror-answers-control")?;
    let control = Host::tiered_cache(
        run,
        &control_root,
        f.store,
        Path::new(&control_dir),
        policy(REPEAT_MS),
        None,
        "mirror-answers-control.log",
    )?;
    let mut peer = control.connect()?;
    answers.compare(&mut peer, evidence::SEALED)?;
    let control_reads = status::Status::read(&mut peer)?;
    let control_cache = tier_cache::Status::parse(peer.tier_cache()?)?;
    ensure(
        mirrored_reads.durable() == control_reads.durable()
            && mirrored_reads.whole_reads == control_reads.whole_reads
            && mirrored_reads.whole_bytes == control_reads.whole_bytes
            && mirrored_reads.frame_reads == control_reads.frame_reads
            && mirrored_reads.frame_bytes == control_reads.frame_bytes,
        "mirror work changed the ordinary tier read counters",
    )?;
    mirrored_cache.build_us = control_cache.build_us;
    ensure(
        mirrored_cache == control_cache && control_cache.store_id == f.store,
        "mirror work changed the transient cache counters",
    )?;
    control.finish(run)?;
    let controls = 2u64;

    // Audit metadata is identical to the single-file control.
    let audit = run
        .cmd(vec![
            "audit".into(),
            root.clone(),
            "--rows=256".into(),
            "--tier-dir".into(),
            dir.clone(),
        ])?
        .0;
    let base = run
        .cmd(vec!["audit".into(), f.base.clone(), "--rows=256".into()])?
        .0;
    ensure(
        audit == base
            && audit["transactions"] == json!(evidence::SEALED)
            && audit["events"] == json!(evidence::SEALED)
            && audit.get("next") == Some(&serde_json::Value::Null),
        "a protected store audited differently from its single-file control",
    )?;

    // Frame mode: durable proofs still build and account exactly while the
    // mirror protects in the background.
    let (frame_root, frame_dir, frame_mirror) = fixture::fresh(run, f, "mirror-answers-frame")?;
    let server = Host::mirrored_read(
        run,
        &frame_root,
        f.store,
        FrameBinding {
            dir: Path::new(&frame_dir),
            policy: policy(REPEAT_MS),
            mode: TIER_READ_FRAME,
        },
        Path::new(&frame_mirror),
        no_cap(REPEAT_MS),
        "mirror-answers-frame.log",
    )?;
    let mut peer = server.connect()?;
    let reads = fixture::wait_frame(&mut peer, f.store)?;
    ensure(
        reads.through == evidence::SEALED
            && reads.ranges == evidence::SEALED_RANGES
            && reads.proof_bytes
                == tier_read::proof_bytes(evidence::SEALED_RANGES, evidence::SEALED)
                    .unwrap_or(u64::MAX)
            && !reads.pending,
        "frame proofs did not reach the routed prefix",
    )?;
    let cut = f.history.view.cut(3);
    let probe = json!({"op":"point","cut":cut,"entity":"/tierread/a","selector":"latest"});
    ensure(
        peer.rpc(probe.clone())? == f.history.expected(&probe)?,
        "a frame-mode protected read differed from replay",
    )?;
    status::accounting(&mut peer)?;
    let protected = fixture::wait_complete(&mut peer, f.store, evidence::SEALED)?;
    ensure(
        protected.created == evidence::SEALED_RANGES && !protected.pending,
        "frame mode did not keep the protection independent",
    )?;
    server.finish(run)?;

    Ok(Answers {
        checks,
        matches: checks,
        audit_transactions: evidence::SEALED,
        audit_events: evidence::SEALED,
        controls,
        modes: 3,
        durable_through: reads.through,
        accounting: 1,
    })
}
