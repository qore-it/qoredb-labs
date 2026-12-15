//! Readiness echo, the unchanged tier schemas and the mode's binding requirement.
use super::super::super::transport::FrameBinding;
use super::super::super::{Host, Result, Run, ensure};
use super::fixture::{Fixture, fresh};
use super::status::{self, Status};
use crate::bench_server::process::SocketDir;
use crate::bench_server::protocol::{TIER_READ_FRAME, TIER_READ_WHOLE, Tier};
use crate::check_store::tier as evidence;
use crate::check_store::tier_read::FAST_MS;
use std::path::Path;

pub(super) const MODE_REQUIRES_TIER: &str = "--tier-read requires --tier-dir";

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<()> {
    let (root, dir) = fresh(run, &f.root, &f.dir, "tierread-admit")?;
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
        "read-admit-whole.log",
    )?;
    ensure(
        server.ready().tier_read.as_deref() == Some(TIER_READ_WHOLE),
        "readiness did not echo the requested whole mode",
    )?;
    let mut peer = server.connect()?;
    let whole = Status::read(&mut peer)?;
    whole.bound(f.store, TIER_READ_WHOLE)?;
    ensure(
        whole.external_through == evidence::SEALED
            && whole.external_ranges == evidence::SEALED_RANGES
            && whole.through == 0
            && whole.ranges == 0
            && !whole.pending,
        "the whole control did not keep the external prefix uncovered",
    )?;

    // The existing tier RPC and its status projection keep their documented shapes.
    let tier = super::super::status::Status::parse(peer.tier()?)?;
    tier.invariants(f.store, Some(policy))?;
    ensure(
        tier.through == evidence::SEALED && tier.partitions == evidence::SEALED_RANGES,
        "the existing tier RPC lost the routed prefix",
    )?;
    status::accounting(&mut peer)?;
    server.finish(run)?;
    let ten = super::super::status::durable(run, &root, Some(&dir))?;
    ensure(
        ten == tier.durable(),
        "status --tier changed shape or content under a frame-capable binary",
    )?;
    let seven = status::durable(run, &root, &dir)?;
    ensure(
        seven == whole.durable(),
        "status --frame-index differs from tier_reads",
    )?;

    // A paused frame binding echoes the mode and indexes nothing.
    let (paused_root, paused_dir) = fresh(run, &f.root, &f.dir, "tierread-admit-paused")?;
    let paused = Tier {
        interval_ms: 25,
        paused: true,
    };
    let server = Host::tiered_read(
        run,
        &paused_root,
        f.store,
        FrameBinding {
            dir: Path::new(&paused_dir),
            policy: paused,
            mode: TIER_READ_FRAME,
        },
        "read-admit-frame.log",
    )?;
    ensure(
        server.ready().tier_read.as_deref() == Some(TIER_READ_FRAME),
        "readiness did not echo the requested frame mode",
    )?;
    let mut peer = server.connect()?;
    let paused_status = Status::read(&mut peer)?;
    paused_status.bound(f.store, TIER_READ_FRAME)?;
    ensure(
        paused_status.external_through == evidence::SEALED
            && paused_status.through == 0
            && paused_status.ranges == 0
            && !paused_status.pending
            && paused_status.built_ranges == 0,
        "a paused frame binding indexed without permission",
    )?;
    server.finish(run)?;

    // The read mode is only meaningful with an external binding.
    let sockets = SocketDir::create(Path::new(&run.session.work))?;
    let socket = sockets.socket("read-admit-mode")?;
    let args = vec![
        "serve".into(),
        paused_root.clone(),
        "--socket".into(),
        socket.display().to_string(),
        "--tier-read".into(),
        TIER_READ_FRAME.into(),
    ];
    run.refused_usage(args, MODE_REQUIRES_TIER)?;
    ensure(
        super::super::files::inventory(Path::new(&paused_dir))?.count() == evidence::SEALED_RANGES,
        "the refused mode changed the external directory",
    )?;
    Ok(())
}
