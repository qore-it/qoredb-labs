//! Both planners are accepted, echoed and refused without their prerequisites.
use super::super::super::{Result, Run, ensure};
use super::fixture::{self, Fixture};
use crate::bench_server::protocol::{FRAME_PACKING_ADAPTIVE, FRAME_PACKING_PLANNED};
use crate::check_store::packing_plan::Mode;

pub(super) fn exercise(run: &mut Run<'_>) -> Result<Fixture> {
    let f = Fixture::create(run)?;
    for (mode, expected) in [
        (FRAME_PACKING_PLANNED, Mode::Planned),
        (FRAME_PACKING_ADAPTIVE, Mode::Adaptive),
    ] {
        let server = fixture::host(
            run,
            &f.modes,
            f.store,
            None,
            mode,
            None,
            &format!("plan-{mode}.log"),
        )?;
        ensure(
            server.ready().frame_packing.as_deref() == Some(mode)
                && server.ready().compact_frames == Some(true)
                && server.ready().partition.as_ref() == Some(&fixture::policy()),
            "readiness did not echo the requested planning policy",
        )?;
        let mut peer = server.connect()?;
        let plan = fixture::plan(&mut peer, f.store)?;
        ensure(
            plan.mode == expected
                && plan.head == fixture::THROUGH
                && plan.through == 0
                && plan.transactions == 0
                && plan.candidates == 0
                && plan.selected == 0
                && plan.observations == 0,
            "an unsealed plan reported sealed work",
        )?;
        server.finish(run)?;
    }

    let sockets = fixture::sockets(run)?;
    let socket = sockets.socket("plan")?;
    let serve = |extra: Vec<String>| {
        let mut args = vec![
            "serve".into(),
            f.modes.clone(),
            "--socket".into(),
            socket.display().to_string(),
        ];
        args.extend(extra);
        args
    };
    run.refused_usage(
        serve(vec!["--frame-packing".into(), FRAME_PACKING_PLANNED.into()]),
        "--frame-packing requires --compact-frames",
    )?;
    run.refused_usage(
        serve(vec![
            "--compact-frames".into(),
            "--frame-packing".into(),
            FRAME_PACKING_ADAPTIVE.into(),
        ]),
        "--compact-frames requires an explicit --partition-rows",
    )?;
    ensure(!socket.exists(), "a refused planning binding left a socket")?;
    Ok(f)
}
