//! A restart rebuilds the protected prefix from the existing mirror without
//! rewriting any object or writing at all.
use super::fixture::{self, REPEAT_MS, no_cap, policy};
use super::protect::Protect;
use super::{Fixture, Host, MirrorBinding, Result, Run, ensure};
use crate::check_store::tier as evidence;
use std::path::Path;
use std::time::{Duration, Instant};

pub(super) struct Restart {
    pub passes: u64,
    pub created: u64,
    pub repaired: u64,
    pub written: u64,
    pub read: u64,
    pub inventory_matches: u64,
    pub immediate: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, protect: &Protect) -> Result<Restart> {
    let before = fixture::inventory(&protect.mirror)?;
    let external = fixture::external_bytes(f);
    let start = Instant::now();
    let server = Host::mirrored(
        run,
        &f.root,
        f.store,
        Path::new(&f.dir),
        policy(REPEAT_MS),
        MirrorBinding {
            dir: Path::new(&protect.mirror),
            options: no_cap(REPEAT_MS),
        },
        "mirror-restart.log",
    )?;
    let mut peer = server.connect()?;
    let status = fixture::wait_complete(&mut peer, f.store, evidence::SEALED)?;
    let immediate = u64::from(start.elapsed() < Duration::from_secs(5));
    ensure(
        immediate == 1,
        "the restart needed more than five seconds to verify the mirror",
    )?;
    ensure(
        status.created == 0
            && status.repaired_primary == 0
            && status.repaired_mirror == 0
            && status.written_bytes == 0
            && status.primary_read_bytes == external * status.passes
            && status.mirror_read_bytes == external * status.passes
            && status.passes >= 1
            && status.checked_ranges == evidence::SEALED_RANGES * status.passes,
        "the restart rewrote or misread the existing mirror",
    )?;
    let after = fixture::inventory(&protect.mirror)?;
    ensure(
        fixture::untouched(&before, &after),
        "the restart rewrote, moved or lost a mirror object",
    )?;
    ensure(
        fixture::matches(f, &protect.mirror)?,
        "the restarted mirror differs from the routed objects",
    )?;
    server.finish(run)?;

    Ok(Restart {
        passes: status.passes,
        created: status.created,
        repaired: status.repaired_primary + status.repaired_mirror,
        written: status.written_bytes,
        read: status.primary_read_bytes + status.mirror_read_bytes,
        inventory_matches: u64::from(fixture::untouched(&before, &after)),
        immediate,
    })
}
