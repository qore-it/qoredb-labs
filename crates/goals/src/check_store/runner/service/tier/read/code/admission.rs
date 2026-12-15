//! Coded admission: eight real slot directories, a disabled control, and the
//! refusals for malformed, over-lost, degraded or exclusive bindings.
use super::{Fixture, Host, Result, Run, ensure, fixture};
use crate::bench_server::process::SocketDir;
use std::path::Path;

pub(super) struct Admission {
    pub enabled: u64,
    pub disabled: u64,
    pub degraded: u64,
    pub refusals: u64,
    pub missing_dirs: u64,
}

fn remove(dir: &str, from: u8, to: u8) -> Result<()> {
    for slot in from..=to {
        std::fs::remove_dir_all(fixture::slot_path(dir, slot))?;
    }
    Ok(())
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Admission> {
    let mut facts = Admission {
        enabled: 0,
        disabled: 0,
        degraded: 0,
        refusals: 0,
        missing_dirs: 0,
    };
    let paused = fixture::paused();

    let root = fixture::store_copy(run, &f.base, "code-admit-store")?;
    let dir = fixture::slots(run, "code-admit")?;
    let server = Host::coded(
        run,
        &root,
        f.store,
        Path::new(&dir),
        &paused,
        None,
        "code-admit.log",
    )?;
    ensure(
        server.ready().tier_code == Some(true) && server.ready().tier == Some(paused),
        "readiness did not echo a paused coded binding",
    )?;
    let mut peer = server.connect()?;
    let status = fixture::status(&mut peer, f.store)?;
    status.whole()?;
    let tier = super::super::super::status::Status::read(&mut peer)?;
    tier.invariants(f.store, Some(paused))?;
    ensure(
        status.external_through == 0
            && status.external_ranges == 0
            && status.created == 0
            && status.reused == 0
            && status.shard_reads == 0
            && status.verified_reads == 0
            && status.written_bytes == 0
            && status.read_bytes == 0
            && tier.through == 0
            && tier.moves == 0,
        "a paused coded bind on a complete directory reported movement or charges",
    )?;
    facts.enabled = 1;
    server.finish(run)?;

    let server = Host::plain(run, &f.base, f.store, "code-control.log")?;
    ensure(
        server.ready().tier_code.is_none_or(|code| !code),
        "a service without a coded binding echoed the flag",
    )?;
    let mut peer = server.connect()?;
    let disabled = fixture::status(&mut peer, f.store)?;
    ensure(
        !disabled.enabled
            && disabled.shards == 0
            && disabled.available_mask == 0
            && disabled.external_through == 0
            && disabled.shard_reads == 0
            && disabled.created == 0,
        "the single-file control reported shards",
    )?;
    facts.disabled = 1;
    server.finish(run)?;

    let sockets = SocketDir::create(Path::new(&run.session.work))?;
    let socket = sockets.socket("check")?;
    let serve = |dir: String, extra: Vec<String>| {
        let mut args = vec![
            "serve".into(),
            root.clone(),
            "--socket".into(),
            socket.display().to_string(),
            "--tier-code".into(),
            dir,
        ];
        args.extend(extra);
        args
    };
    let over = fixture::slots(run, "code-over-lost")?;
    remove(&over, 0, 4)?;
    run.refused(
        serve(over, vec!["--tier-paused".into()]),
        "more than two pairs",
    )?;
    facts.refusals += 1;

    let malformed = fixture::slots(run, "code-malformed")?;
    std::fs::remove_dir(fixture::slot_path(&malformed, 0))?;
    std::fs::write(fixture::slot_path(&malformed, 0), b"not a directory")?;
    run.refused(
        serve(malformed, vec!["--tier-paused".into()]),
        "tier must be an existing real directory",
    )?;
    facts.refusals += 1;

    let plain = fixture::slots(run, "code-exclusive")?;
    run.refused_usage(
        serve(plain.clone(), vec!["--tier-pool".into(), plain.clone()]),
        "--tier-dir, --tier-pool and --tier-code are mutually exclusive",
    )?;
    facts.refusals += 1;
    run.refused_usage(
        serve(plain.clone(), vec!["--tier-dir".into(), plain.clone()]),
        "--tier-dir, --tier-pool and --tier-code are mutually exclusive",
    )?;
    facts.refusals += 1;
    let mirror = Path::new(&run.session.work).join("code-mirror");
    std::fs::create_dir(&mirror)?;
    run.refused_usage(
        serve(
            plain,
            vec!["--mirror-dir".into(), mirror.display().to_string()],
        ),
        "--mirror-dir cannot be combined with --tier-code",
    )?;
    facts.refusals += 1;

    let degraded = fixture::slots(run, "code-degraded")?;
    remove(&degraded, 0, 3)?;
    facts.missing_dirs = 4;
    run.refused(
        serve(degraded.clone(), vec!["--tier-ms".into(), "25".into()]),
        "degraded tier pool requires --tier-paused",
    )?;
    ensure(!socket.exists(), "coded refusal left a socket")?;
    drop(sockets);
    facts.refusals += 1;

    let server = Host::coded(
        run,
        &root,
        f.store,
        Path::new(&degraded),
        &paused,
        None,
        "code-degraded.log",
    )?;
    ensure(
        server.ready().tier_code == Some(true),
        "a paused degraded coded binding was not echoed",
    )?;
    let mut peer = server.connect()?;
    let status = fixture::status(&mut peer, f.store)?;
    ensure(
        status.enabled && status.available_mask == 0xf0 && status.shards == 4,
        "a two-group loss did not report exactly the four surviving slots",
    )?;
    facts.degraded = 1;
    server.finish(run)?;
    Ok(facts)
}
