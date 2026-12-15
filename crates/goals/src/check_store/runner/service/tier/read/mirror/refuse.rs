//! The failing controls: no valid donor stops the live owner, the offline page
//! refuses, a malformed object and overlapping directories are rejected, and an
//! older operator line cannot silently run unmirrored.
use super::fixture;
use super::recover::complete;
use super::{Fixture, Result, Run, ensure};
use crate::bench_server::process::SocketDir;
use crate::bench_server::protocol::{Mirror, Tier, accept_mirror, accept_readiness, parse_ready};
use std::path::Path;

pub(super) struct Refuse {
    pub denied: u64,
    pub written: u64,
    pub repairs: u64,
    pub overlap: u64,
    pub older: u64,
    pub malformed: u64,
    pub refusals: u64,
}

fn repair(run: &mut Run<'_>, root: &str, dir: &str, mirror: &str, reason: &str) -> Result<()> {
    run.refused(
        vec![
            "repair-tier".into(),
            root.into(),
            "--tier-dir".into(),
            dir.into(),
            "--mirror-dir".into(),
            mirror.into(),
            "--ranges".into(),
            "256".into(),
        ],
        reason,
    )
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Refuse> {
    let names = fixture::object_names(f);
    let (root, dir, mirror) = fixture::fresh(run, f, "mirror-refuse")?;
    complete(run, &root, &dir, &mirror, f, "mirror-refuse-seed.log")?;
    fixture::remove(&dir, &names[0])?;
    fixture::remove(&mirror, &names[0])?;
    let damaged_dir = fixture::inventory(&dir)?;
    let damaged_mirror = fixture::inventory(&mirror)?;

    let sockets = SocketDir::create(Path::new(&run.session.work))?;
    let socket = sockets.socket("check")?;
    let serve = |secondary: &str| {
        vec![
            "serve".into(),
            root.clone(),
            "--socket".into(),
            socket.display().to_string(),
            "--tier-dir".into(),
            dir.clone(),
            "--mirror-dir".into(),
            secondary.into(),
        ]
    };
    run.refused(serve(&mirror), "referenced tier object is missing")?;
    run.refused_usage(serve(&dir), "must be separate directories")?;
    repair(
        run,
        &root,
        &dir,
        &mirror,
        "neither tier nor mirror matches the catalog",
    )?;
    ensure(
        !socket.exists()
            && fixture::untouched(&damaged_dir, &fixture::inventory(&dir)?)
            && fixture::untouched(&damaged_mirror, &fixture::inventory(&mirror)?),
        "a refused binding wrote or removed an object",
    )?;

    drop(sockets);

    // A referenced object that is not a single regular file is malformed.
    let (bad_root, bad_dir, bad_mirror) = fixture::fresh(run, f, "mirror-refuse-bad")?;
    complete(
        run,
        &bad_root,
        &bad_dir,
        &bad_mirror,
        f,
        "mirror-refuse-bad-seed.log",
    )?;
    fixture::remove(&bad_mirror, &names[1])?;
    std::fs::hard_link(
        Path::new(&bad_dir).join(&names[1]),
        Path::new(&bad_mirror).join(&names[1]),
    )?;
    repair(
        run,
        &bad_root,
        &bad_dir,
        &bad_mirror,
        "not a single regular file",
    )?;

    // An older readiness line omits the mirror; it must not be accepted when
    // an explicit mirror was requested.
    let older = parse_ready(
        r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"tier":{"interval_ms":25,"paused":false}}"#,
    )?;
    let mirror_options = Mirror::default();
    let older = !accept_mirror(Some(&mirror_options), older.mirror.as_ref())
        && !accept_readiness(
            &older,
            Some(&Tier::default()),
            None,
            None,
            Some(&mirror_options),
        );
    ensure(older, "an older readiness line was accepted as mirrored")?;

    Ok(Refuse {
        denied: 1,
        written: 0,
        repairs: 0,
        overlap: 1,
        older: u64::from(older),
        malformed: 1,
        refusals: 5,
    })
}
