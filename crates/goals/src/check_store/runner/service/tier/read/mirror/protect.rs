//! The first bounded step protects one range immediately; a second bind
//! completes the prefix and further healthy passes read both copies only.
use super::fixture::{self, MIRROR_MS, REPEAT_MS, no_cap, policy};
use super::{Fixture, Host, MirrorBinding, Result, Run, ensure};
use crate::check_store::tier as evidence;
use std::path::Path;
use std::time::{Duration, Instant};

pub(super) struct Protect {
    pub mirror: String,
    pub first_created: u64,
    pub first_written: u64,
    pub first_read: u64,
    pub passes: u64,
    pub created: u64,
    pub written: u64,
    pub primary_read: u64,
    pub mirror_read: u64,
    pub checked: u64,
    pub inventory_matches: u64,
    pub healthy_passes: u64,
    pub healthy_checked: u64,
    pub healthy_read: u64,
    pub healthy_written: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Protect> {
    let mirror = fixture::directory(run, "mirror-pass")?;
    let external = fixture::external_bytes(f);
    let first_size = fixture::size(f, 0);
    let routed = fixture::inventory(&f.dir)?;

    // The first step must be immediate even at the longest interval.
    let start = Instant::now();
    let server = Host::mirrored(
        run,
        &f.root,
        f.store,
        Path::new(&f.dir),
        policy(MIRROR_MS),
        MirrorBinding {
            dir: Path::new(&mirror),
            options: no_cap(MIRROR_MS),
        },
        "mirror-pass.log",
    )?;
    ensure(
        server.ready().mirror == Some(no_cap(MIRROR_MS).effective()),
        "readiness did not echo the requested mirror object",
    )?;
    let mut peer = server.connect()?;
    let first = fixture::wait_first(&mut peer, f.store)?;
    ensure(
        start.elapsed() < Duration::from_secs(5),
        "the first protection step was not immediate",
    )?;
    ensure(
        first.through == evidence::ROWS as u64
            && first.ranges == 1
            && first.bytes == first_size
            && first.passes == 0
            && first.pending
            && !first.limited
            && first.created == 1
            && first.repaired_primary == 0
            && first.repaired_mirror == 0
            && first.written_bytes == first_size
            && first.primary_read_bytes == first_size
            && first.mirror_read_bytes == first_size
            && first.checked_ranges == 1,
        "the immediate step did not protect exactly the first whole range",
    )?;
    server.finish(run)?;

    // A fast bind completes the prefix and keeps only completing sweeps.
    let server = Host::mirrored(
        run,
        &f.root,
        f.store,
        Path::new(&f.dir),
        policy(REPEAT_MS),
        MirrorBinding {
            dir: Path::new(&mirror),
            options: no_cap(REPEAT_MS),
        },
        "mirror-repeat.log",
    )?;
    let mut peer = server.connect()?;
    let before = fixture::wait_complete(&mut peer, f.store, evidence::SEALED)?;
    ensure(
        before.created == evidence::SEALED_RANGES - 1
            && before.repaired_primary == 0
            && before.repaired_mirror == 0
            && before.written_bytes == external - first_size
            && before.primary_read_bytes == external * before.passes
            && before.mirror_read_bytes == external * before.passes
            && before.checked_ranges == evidence::SEALED_RANGES * before.passes,
        "the completing bind did not copy the remaining ranges exactly",
    )?;
    ensure(
        fixture::matches(f, &mirror)?,
        "the mirror inventory differs from the routed objects",
    )?;
    ensure(
        fixture::same(&routed, &fixture::inventory(&f.dir)?),
        "protection changed an externally routed object",
    )?;
    let after = fixture::wait_passes(&mut peer, f.store, before.passes + 1)?;
    let passes = after
        .passes
        .checked_sub(before.passes)
        .ok_or_else(|| super::invalid("the complete sweep count rewound"))?;
    let checked = after
        .checked_ranges
        .checked_sub(before.checked_ranges)
        .ok_or_else(|| super::invalid("the checked range count rewound"))?;
    let primary = after
        .primary_read_bytes
        .checked_sub(before.primary_read_bytes)
        .ok_or_else(|| super::invalid("the primary read count rewound"))?;
    let mirrored = after
        .mirror_read_bytes
        .checked_sub(before.mirror_read_bytes)
        .ok_or_else(|| super::invalid("the mirror read count rewound"))?;
    ensure(
        passes > 0
            && after.created == before.created
            && after.repaired_primary == before.repaired_primary
            && after.repaired_mirror == before.repaired_mirror
            && after.written_bytes == before.written_bytes
            && checked == evidence::SEALED_RANGES * passes
            && primary + mirrored == external * 2 * passes,
        "a healthy repeat swept, read or wrote something else",
    )?;
    server.finish(run)?;

    Ok(Protect {
        mirror,
        first_created: first.created,
        first_written: first.written_bytes,
        first_read: first.primary_read_bytes + first.mirror_read_bytes,
        passes: before.passes,
        created: before.created,
        written: before.written_bytes,
        primary_read: before.primary_read_bytes,
        mirror_read: before.mirror_read_bytes,
        checked: before.checked_ranges,
        inventory_matches: 1,
        healthy_passes: passes,
        healthy_checked: checked,
        healthy_read: primary + mirrored,
        healthy_written: after.written_bytes - before.written_bytes,
    })
}
