//! The same restored history served by an operator without any packing flag:
//! both packed copies must answer every replayed probe identically.
use super::super::{Host, Result, Run, ensure};
use super::answers::Answers;
use super::fixture::{self, Fixture};
use crate::bench_server::protocol::{FRAME_PACKING_OFF, Tier};
use crate::check_store::packing as evidence;
use std::path::Path;

fn policy() -> Tier {
    Tier {
        interval_ms: 25,
        paused: true,
    }
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, answers: &Answers) -> Result<()> {
    for (root, dir, log) in [
        (
            &f.independent,
            &f.independent_dir,
            "packing-independent-plain.log",
        ),
        (&f.temporal, &f.temporal_dir, "packing-temporal-plain.log"),
    ] {
        let server = Host::tiered(run, root, f.store, Path::new(dir), &policy(), log)?;
        ensure(
            server.ready().frame_packing.as_deref() == Some(FRAME_PACKING_OFF)
                && server.ready().compact_frames.is_none_or(|opt| !opt),
            "a plain operator claimed a packing policy",
        )?;
        let mut peer = server.connect()?;
        let status = fixture::status(&mut peer, f.store)?;
        status.check()?;
        ensure(
            status.mode == FRAME_PACKING_OFF
                && status.packed_layout
                && status.through == evidence::HEAD
                && status.batches == 0
                && status.output_bytes == 0,
            "the plain rebind did not serve the packed layout with clean counters",
        )?;
        answers.compare(&mut peer, "the plain packing rebind")?;
        server.finish(run)?;
    }
    Ok(())
}
