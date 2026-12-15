//! A capped bind protects exactly one whole range, then reports the limit and
//! keeps re-verifying that range without writing again.
use super::fixture::{self, REPEAT_MS, options, policy};
use super::{Fixture, Host, MirrorBinding, Result, Run, ensure};
use crate::check_store::tier as evidence;
use std::path::Path;

pub(super) struct Partial {
    pub through: u64,
    pub ranges: u64,
    pub bytes: u64,
    pub checked: u64,
    pub passes: u64,
    pub limited: bool,
    pub pending: bool,
    pub created: u64,
    pub written: u64,
    pub primary_read: u64,
    pub mirror_read: u64,
    pub rechecks: u64,
    pub recheck_written: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Partial> {
    let mirror = fixture::directory(run, "mirror-partial")?;
    let first = fixture::size(f, 0);
    let cap = options(Some(REPEAT_MS), Some(first));
    let server = Host::mirrored(
        run,
        &f.root,
        f.store,
        Path::new(&f.dir),
        policy(REPEAT_MS),
        MirrorBinding {
            dir: Path::new(&mirror),
            options: cap,
        },
        "mirror-partial.log",
    )?;
    let mut peer = server.connect()?;
    let status = fixture::wait_limited(&mut peer, f.store)?;
    ensure(
        status.through == evidence::ROWS as u64
            && status.ranges == 1
            && status.bytes == first
            && status.checked_ranges >= 1
            && status.passes == 0
            && status.limited
            && status.pending
            && status.created == 1
            && status.repaired_primary == 0
            && status.repaired_mirror == 0
            && status.written_bytes == first
            && status.primary_read_bytes == first * status.checked_ranges
            && status.mirror_read_bytes == first * status.checked_ranges,
        "a capped fresh copy did not protect exactly the first whole range",
    )?;
    ensure(
        fixture::inventory(&mirror)?.len() == 1,
        "a capped fresh copy wrote more than one object",
    )?;
    let rechecked = fixture::wait_checked(&mut peer, f.store, status.checked_ranges + 1)?;
    ensure(
        rechecked.through == status.through
            && rechecked.written_bytes == status.written_bytes
            && rechecked.created == status.created
            && rechecked.repaired_primary == 0
            && rechecked.repaired_mirror == 0
            && rechecked.passes == 0
            && rechecked.limited
            && rechecked.pending,
        "a capped repeat moved, wrote or passed the limited prefix",
    )?;
    let rechecks = rechecked
        .checked_ranges
        .checked_sub(status.checked_ranges)
        .ok_or_else(|| super::invalid("the capped checked count rewound"))?;
    server.finish(run)?;

    Ok(Partial {
        through: status.through,
        ranges: status.ranges,
        bytes: status.bytes,
        checked: status.checked_ranges,
        passes: status.passes,
        limited: status.limited,
        pending: status.pending,
        created: status.created,
        written: status.written_bytes,
        primary_read: status.primary_read_bytes,
        mirror_read: status.mirror_read_bytes,
        rechecks,
        recheck_written: rechecked.written_bytes - status.written_bytes,
    })
}
