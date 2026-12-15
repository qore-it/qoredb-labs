//! Whole reads are the old control: they never extend coverage or proofs.
use super::super::super::transport::FrameBinding;
use super::super::super::{Host, Result, Run, ensure};
use super::fixture::{Fixture, fresh};
use super::status::{self, Status};
use crate::bench_server::protocol::{TIER_READ_WHOLE, Tier};
use crate::check_store::tier as evidence;
use crate::check_store::tier_read::FAST_MS;
use serde_json::Value;
use std::path::Path;

pub(super) struct Control {
    pub through: u64,
    pub ranges: u64,
    pub built_transactions: u64,
    pub frame_reads: u64,
    pub whole: u64,
    pub bytes: u64,
    pub points: u64,
    pub matches: u64,
    pub unbound_points: u64,
    pub unbound_reads: u64,
}

fn probes(f: &Fixture) -> Vec<(Value, Value)> {
    let mut probes = Vec::new();
    for cut in [evidence::FIRST, 6, 9, evidence::SEALED] {
        let cut = f.history.view.cut(cut);
        for key in ["a", "b", "c"] {
            probes.push((
                status::point(&cut, &format!("/tierread/{key}")),
                cut.clone(),
            ));
        }
    }
    probes
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Control> {
    let (root, dir) = fresh(run, &f.root, &f.dir, "tierread-whole")?;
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
            mode: TIER_READ_WHOLE,
        },
        "read-whole.log",
    )?;
    ensure(
        server.ready().tier_read.as_deref() == Some(TIER_READ_WHOLE),
        "readiness did not echo the whole read mode",
    )?;
    let mut peer = server.connect()?;
    let before = Status::read(&mut peer)?;
    before.bound(f.store, TIER_READ_WHOLE)?;
    ensure(
        before.external_through == evidence::SEALED
            && before.external_ranges == evidence::SEALED_RANGES
            && before.through == 0
            && before.ranges == 0
            && before.built_transactions == 0
            && !before.pending,
        "the whole control changed the exposed prefix or built proofs",
    )?;

    let mut points = 0u64;
    let mut matches = 0u64;
    for (probe, cut) in probes(f) {
        let expected = f.history.expected(&probe)?;
        ensure(
            peer.rpc(probe)? == expected,
            &format!(
                "whole control point at {} differs from replay",
                cut["sequence"]
            ),
        )?;
        points += 1;
        matches += 1;
    }
    let after = Status::read(&mut peer)?;
    ensure(
        after.frame_reads == 0 && after.frame_bytes == 0,
        "a whole read counted frame work",
    )?;
    ensure(
        before.whole_reads == 0
            && after.whole_reads == evidence::SEALED
            && after.whole_bytes == f.inventory.whole_bytes,
        "whole control charge differs from the independent object inventory",
    )?;
    ensure(
        after.through == 0 && after.ranges == 0 && after.proof_bytes == 0 && !after.pending,
        "whole reads extended coverage",
    )?;
    status::accounting(&mut peer)?;
    server.finish(run)?;
    let durable = status::durable(run, &root, &dir)?;
    ensure(
        durable == after.durable(),
        "status --frame-index differs from the whole accounting",
    )?;

    let server = Host::plain(run, &f.base, f.store, "read-unbound.log")?;
    ensure(
        server.ready().tier.is_none(),
        "an unbound store echoed a tier binding",
    )?;
    let mut peer = server.connect()?;
    let local = Status::read(&mut peer)?;
    ensure(
        local.mode == TIER_READ_WHOLE
            && local.external_through == 0
            && local.through == 0
            && local.ranges == 0
            && local.proof_bytes == 0
            && local.frame_reads == 0
            && local.whole_reads == 0
            && local.built_transactions == 0,
        "a local store counted external frame work",
    )?;
    let mut unbound = 0u64;
    for (probe, _) in probes(f) {
        let expected = f.history.expected(&probe)?;
        ensure(
            peer.rpc(probe)? == expected,
            "an unbound local point differs from replay",
        )?;
        unbound += 1;
    }
    let stopped = Status::read(&mut peer)?;
    ensure(
        stopped.frame_reads == 0 && stopped.whole_reads == 0 && stopped.frame_bytes == 0,
        "local reads were counted as external object reads",
    )?;
    server.finish(run)?;
    Ok(Control {
        through: after.through,
        ranges: after.ranges,
        built_transactions: after.built_transactions,
        frame_reads: after.frame_reads,
        whole: 1,
        bytes: after.whole_bytes,
        points,
        matches,
        unbound_points: unbound,
        unbound_reads: stopped.whole_reads,
    })
}
