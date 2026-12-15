//! Readiness, budgets, the flat schema and the flag's mode restriction.
use super::shared::{cache, cold, open, proof_free};
use super::{Fixture, FrameBinding, Host, Result, Run, ensure, files, status};
use crate::bench_server::process::SocketDir;
use crate::bench_server::protocol::{
    DEFAULT_TIER_CACHE_BYTES, TIER_READ_AUTO, TIER_READ_FRAME, TIER_READ_WHOLE, Tier,
};
use crate::check_store::tier as evidence;
use crate::check_store::tier_cache::Status as CacheStatus;
use std::path::Path;

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<()> {
    let (root, dir) = proof_free(run, f, "tiercache-admit")?;
    let server = open(run, &root, f.store, &dir, None, "cache-admit-default.log")?;
    ensure(
        server.ready().tier_read.as_deref() == Some(TIER_READ_AUTO)
            && server.ready().tier_cache_bytes == Some(DEFAULT_TIER_CACHE_BYTES),
        "readiness did not echo auto with the default budget",
    )?;
    let mut peer = server.connect()?;
    let reads = status::Status::read(&mut peer)?;
    reads.bound(f.store, TIER_READ_AUTO)?;
    ensure(
        reads.external_through == evidence::SEALED
            && reads.external_ranges == evidence::SEALED_RANGES
            && reads.through == 0
            && reads.ranges == 0
            && reads.proof_bytes == 0
            && !reads.pending
            && reads.built_ranges == 0
            && reads.frame_reads == 0,
        "auto started with durable proofs or missing external history",
    )?;
    let default = cache(&mut peer, f.store)?;
    ensure(
        default.budget_bytes == DEFAULT_TIER_CACHE_BYTES as u64
            && default.protected_limit == 786_432
            && default.entry_limit == 8192
            && cold(&default),
        "the default budget, protected limit or entry limit is wrong",
    )?;
    server.finish(run)?;

    let server = open(run, &root, f.store, &dir, Some(448), "cache-admit-448.log")?;
    ensure(
        server.ready().tier_cache_bytes == Some(448),
        "readiness did not echo an explicit budget",
    )?;
    let mut peer = server.connect()?;
    let explicit = cache(&mut peer, f.store)?;
    ensure(
        explicit.budget_bytes == 448 && explicit.protected_limit == 336 && cold(&explicit),
        "the 448-byte budget does not protect one 3-position range",
    )?;
    server.finish(run)?;

    // The old paths keep their exact flat schema with zero cache state.
    for mode in [TIER_READ_WHOLE, TIER_READ_FRAME] {
        let server = Host::tiered_read(
            run,
            &root,
            f.store,
            FrameBinding {
                dir: Path::new(&dir),
                policy: Tier {
                    paused: true,
                    ..Default::default()
                },
                mode,
            },
            &format!("cache-admit-{mode}.log"),
        )?;
        let zero = CacheStatus::parse(server.connect()?.tier_cache()?)?;
        ensure(
            server.ready().tier_cache_bytes.is_none()
                && zero.store_id == f.store
                && zero.mode == mode
                && zero.budget_bytes == 0,
            "a non-auto mode reported cache state",
        )?;
        server.finish(run)?;
    }

    // Only auto, and only within the documented byte range, accepts the flag.
    let sockets = SocketDir::create(Path::new(&run.session.work))?;
    for (name, mode, budget, bound) in [
        ("zero", Some(TIER_READ_AUTO), "0", true),
        ("large", Some(TIER_READ_AUTO), "16777217", true),
        ("whole", Some(TIER_READ_WHOLE), "448", true),
        ("frame", Some(TIER_READ_FRAME), "448", true),
        ("unset", None, "448", true),
        ("unbound", Some(TIER_READ_AUTO), "448", false),
    ] {
        let socket = sockets.socket(name)?;
        let mut args = vec![
            "serve".into(),
            root.clone(),
            "--socket".into(),
            socket.display().to_string(),
        ];
        if bound {
            args.extend(["--tier-dir".into(), dir.clone()]);
        }
        if let Some(mode) = mode {
            args.extend(["--tier-read".into(), mode.into()]);
        }
        args.extend(["--tier-cache-bytes".into(), budget.into()]);
        run.refused_usage(
            args,
            if bound {
                "--tier-cache-bytes"
            } else {
                "--tier-dir"
            },
        )?;
        ensure(
            !socket.exists(),
            "refused cache configuration left a socket",
        )?;
    }
    ensure(
        files::inventory(Path::new(&dir))?.count() == evidence::SEALED_RANGES,
        "a refused cache flag changed the external directory",
    )
}
