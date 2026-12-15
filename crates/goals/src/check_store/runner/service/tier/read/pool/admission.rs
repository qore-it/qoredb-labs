//! Pool admission: eight real slot directories, a disabled control, and the
//! refusals for malformed, over-lost and unpaused degraded bindings.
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

fn remove(pool: &str, from: u8, to: u8) -> Result<()> {
    for slot in from..=to {
        std::fs::remove_dir_all(fixture::slot_path(pool, slot))?;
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

    let pool = fixture::pool(run, "pool-admit")?;
    let server = Host::pooled(
        run,
        &f.base,
        f.store,
        Path::new(&pool),
        &paused,
        "pool-admit.log",
    )?;
    ensure(
        server.ready().tier_pool == Some(true) && server.ready().tier == Some(paused),
        "readiness did not echo a paused pool binding",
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
            && status.read_attempts == 0
            && status.written_bytes == 0
            && tier.through == 0
            && tier.moves == 0,
        "a paused pool bind on a complete directory reported movement or charges",
    )?;
    facts.enabled = 1;
    server.finish(run)?;

    let server = Host::plain(run, &f.base, f.store, "pool-control.log")?;
    ensure(
        server.ready().tier_pool.is_none_or(|pool| !pool),
        "a service without a pool echoed the pool flag",
    )?;
    let mut peer = server.connect()?;
    let disabled = fixture::status(&mut peer, f.store)?;
    ensure(
        !disabled.enabled
            && disabled.available_mask == 0
            && disabled.replicas == 0
            && disabled.external_through == 0
            && disabled.read_attempts == 0,
        "the single-file control reported a pool",
    )?;
    facts.disabled = 1;
    server.finish(run)?;

    let sockets = SocketDir::create(Path::new(&run.session.work))?;
    let socket = sockets.socket("check")?;
    let serve = |pool: &str, paused: bool| {
        let mut args = vec![
            "serve".into(),
            f.base.clone(),
            "--socket".into(),
            socket.display().to_string(),
            "--tier-pool".into(),
            pool.into(),
        ];
        if paused {
            args.push("--tier-paused".into());
        }
        args
    };
    let missing = fixture::directory(run, "pool-missing")?;
    run.refused(
        serve(&missing, true),
        "missing members in more than two pairs",
    )?;
    facts.refusals += 1;

    let malformed = fixture::pool(run, "pool-malformed")?;
    std::fs::remove_dir(fixture::slot_path(&malformed, 0))?;
    std::fs::write(fixture::slot_path(&malformed, 0), b"not a directory")?;
    run.refused(
        serve(&malformed, true),
        "tier must be an existing real directory",
    )?;
    facts.refusals += 1;

    let over = fixture::pool(run, "pool-over-lost")?;
    remove(&over, 0, 5)?;
    run.refused(serve(&over, true), "missing members in more than two pairs")?;
    facts.refusals += 1;

    let degraded = fixture::pool(run, "pool-degraded")?;
    remove(&degraded, 0, 3)?;
    facts.missing_dirs = 4;
    run.refused(
        serve(&degraded, false),
        "degraded tier pool requires --tier-paused",
    )?;
    ensure(!socket.exists(), "pool refusal left a socket")?;
    drop(sockets);
    facts.refusals += 1;

    let server = Host::pooled(
        run,
        &f.base,
        f.store,
        Path::new(&degraded),
        &paused,
        "pool-degraded.log",
    )?;
    ensure(
        server.ready().tier_pool == Some(true),
        "a paused degraded pool was not echoed",
    )?;
    let mut peer = server.connect()?;
    let status = fixture::status(&mut peer, f.store)?;
    ensure(
        status.enabled && status.available_mask == 0xf0 && status.replicas == 3,
        "a two-pair loss did not report exactly the four surviving slots",
    )?;
    facts.degraded = 1;
    server.finish(run)?;
    Ok(facts)
}
