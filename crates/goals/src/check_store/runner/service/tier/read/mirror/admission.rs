//! Readiness echo for an explicit, default and disabled protection object,
//! and the three read modes staying independent of it.
use super::fixture::{self, REPEAT_MS, options, policy};
use super::{
    Fixture, FrameBinding, Host, Mirror, MirrorBinding, Result, Run, TIER_READ_AUTO, ensure,
};
use crate::bench_server::protocol::{TIER_READ_FRAME, TIER_READ_WHOLE};
use crate::check_store::tier as evidence;
use crate::check_store::tier_mirror;
use std::path::Path;

pub(super) struct Admission {
    pub disabled: u64,
    pub explicit: u64,
    pub default: u64,
    pub modes: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Admission> {
    // A service without a tier binding reports a disabled mirror, never zeros
    // that could be mistaken for a completed sweep.
    let server = Host::plain(run, &f.base, f.store, "mirror-plain.log")?;
    ensure(
        server.ready().mirror.is_none(),
        "a service without a mirror directory echoed one",
    )?;
    let mut peer = server.connect()?;
    let off = tier_mirror::Status::parse(peer.tier_mirror()?)?;
    off.bound(f.store)?;
    ensure(
        off.options.is_none()
            && off.through == 0
            && off.ranges == 0
            && off.bytes == 0
            && off.passes == 0
            && !off.pending
            && !off.limited
            && off.checked_ranges == 0,
        "a disabled mirror reported protection state",
    )?;
    server.finish(run)?;

    let explicit = options(Some(25), Some(300));
    let dir = fixture::directory(run, "mirror-admit-explicit")?;
    let server = Host::mirrored(
        run,
        &f.root,
        f.store,
        Path::new(&f.dir),
        policy(fixture::MIRROR_MS),
        MirrorBinding {
            dir: Path::new(&dir),
            options: explicit,
        },
        "mirror-admit-explicit.log",
    )?;
    ensure(
        server.ready().mirror
            == Some(Mirror {
                interval_ms: 25,
                max_bytes: 300,
            }),
        "readiness did not echo the explicit mirror options",
    )?;
    let mut peer = server.connect()?;
    let status = fixture::status(&mut peer, f.store)?;
    ensure(
        status.options
            == Some(Mirror {
                interval_ms: 25,
                max_bytes: 300,
            })
            && status.external_through == evidence::SEALED,
        "the explicit mirror status changed its options or external prefix",
    )?;
    server.finish(run)?;

    let defaults = options(None, None);
    let dir = fixture::directory(run, "mirror-admit-default")?;
    let server = Host::mirrored(
        run,
        &f.root,
        f.store,
        Path::new(&f.dir),
        policy(fixture::MIRROR_MS),
        MirrorBinding {
            dir: Path::new(&dir),
            options: defaults,
        },
        "mirror-admit-default.log",
    )?;
    ensure(
        server.ready().mirror == Some(Mirror::default()),
        "readiness did not echo the operator defaults",
    )?;
    let mut peer = server.connect()?;
    ensure(
        fixture::status(&mut peer, f.store)?.options == Some(Mirror::default()),
        "the default mirror status is not the readiness object",
    )?;
    server.finish(run)?;

    // The three read modes stay independent of protection.
    for (index, mode) in [TIER_READ_WHOLE, TIER_READ_FRAME, TIER_READ_AUTO]
        .into_iter()
        .enumerate()
    {
        let name = format!("mirror-admit-mode-{index}");
        let (root, dir, mirror) = fixture::fresh(run, f, &name)?;
        let server = Host::mirrored_read(
            run,
            &root,
            f.store,
            FrameBinding {
                dir: Path::new(&dir),
                policy: policy(REPEAT_MS),
                mode,
            },
            Path::new(&mirror),
            options(None, None),
            &format!("{name}.log"),
        )?;
        ensure(
            server.ready().mirror == Some(Mirror::default())
                && server.ready().tier_read.as_deref() == Some(mode),
            "a read mode did not keep the mirror binding and its own echo",
        )?;
        let mut peer = server.connect()?;
        ensure(
            fixture::status(&mut peer, f.store)?.options == Some(Mirror::default()),
            "a read mode changed the protection options",
        )?;
        server.finish(run)?;
    }

    Ok(Admission {
        disabled: 1,
        explicit: 1,
        default: 1,
        modes: 3,
    })
}
