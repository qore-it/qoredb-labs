//! Admission of the grouped width and the batched scrub: the echo rules, the
//! bounded ranges and four refused serve lines.
use super::{Control, Fixture, Result, Run, WIDTH, copy_run, ensure, paused, slots, tools};
use crate::bench_server::process::SocketDir;
use crate::check_store::extent::{MAX_WIDTH, MIN_WIDTH, batch, lanes};
use std::path::Path;

fn serve(root: &str, socket: &Path, extra: Vec<String>) -> Vec<String> {
    let mut args = vec![
        "serve".into(),
        root.into(),
        "--socket".into(),
        socket.display().to_string(),
    ];
    args.extend(extra);
    args
}

pub(super) struct Admission {
    pub enabled: u64,
    pub disabled: u64,
    pub usage: u64,
    pub refusals: u64,
    pub malformed: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, _control: &Control) -> Result<Admission> {
    ensure(
        batch(1) && batch(MAX_WIDTH) && !batch(0) && !batch(MAX_WIDTH + 1),
        "the batch bound is not 1..=256",
    )?;
    ensure(
        lanes(8, 8) && lanes(2, 2) && !lanes(2, 3) && !lanes(8, 9),
        "the lane bound is not 1..=min(batch, 8)",
    )?;
    ensure(
        WIDTH >= MIN_WIDTH && WIDTH <= MAX_WIDTH,
        "the fixture width is outside 2..=256",
    )?;
    let root = copy_run(run, &f.root, "extent-admit-store")?;
    let dir = slots(run, "extent-admit")?;
    let server = tools::grouped(
        run,
        &root,
        f,
        &dir,
        tools::launch(&paused(), None, None, 1, 1),
        "extent-admit-plain.log",
    )?;
    ensure(
        server.ready().code_extent_ranges.is_none(),
        "an unrequested width was echoed on a coded bind",
    )?;
    let mut peer = server.connect()?;
    let plain = tools::layout_of(&mut peer, f.store, 0)?;
    ensure(
        plain.width == 0 && !plain.durable && plain.extents == 0 && plain.files == 0,
        "an unrequested width reported a grouped layout",
    )?;
    server.finish(run)?;

    let sockets = SocketDir::create(Path::new(&run.session.work))?;
    let socket = sockets.socket("check")?;
    let cases = [
        (
            vec!["--code-extent-ranges".into(), "5".into()],
            "--code-extent-ranges requires --tier-code",
        ),
        (
            vec![
                "--tier-code".into(),
                dir.clone(),
                "--code-extent-ranges".into(),
                "1".into(),
                "--tier-paused".into(),
            ],
            "--code-extent-ranges must be 2..=256",
        ),
        (
            vec![
                "--tier-code".into(),
                dir.clone(),
                "--code-scrub-batch".into(),
                "2".into(),
                "--tier-paused".into(),
            ],
            "--code-scrub-batch and --code-scrub-lanes require an explicit --code-scrub-ms",
        ),
        (
            vec![
                "--tier-code".into(),
                dir.clone(),
                "--code-scrub-ms".into(),
                "1".into(),
                "--code-scrub-batch".into(),
                "2".into(),
                "--code-scrub-lanes".into(),
                "3".into(),
                "--tier-paused".into(),
            ],
            "--code-scrub-lanes must not exceed --code-scrub-batch",
        ),
    ];
    for (extra, reason) in cases {
        run.refused_usage(serve(&root, &socket, extra), reason)?;
    }
    ensure(!socket.exists(), "a refused extent line left a socket")?;
    drop(sockets);
    Ok(Admission {
        enabled: 1,
        disabled: 1,
        usage: 4,
        refusals: 4,
        malformed: 3,
    })
}
