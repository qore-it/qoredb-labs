//! Normal open needs intact endpoints; interior loss is repairable online.
use super::fixture::{self, Damage, REPEAT_MS, no_cap, policy};
use super::{Fixture, Host, MirrorBinding, Result, Run, ensure};
use crate::check_store::tier as evidence;
use std::path::Path;

pub(super) struct Recover {
    pub cases: u64,
    pub created: u64,
    pub repaired_primary: u64,
    pub repaired_mirror: u64,
    pub written: u64,
    pub primary_read: u64,
    pub mirror_read: u64,
    pub passes: u64,
}

fn cases() -> [Damage; 3] {
    let count = evidence::SEALED_RANGES as usize;
    let mut mirror_missing = Damage::healthy(count);
    mirror_missing.mirror_present = vec![false; count];
    mirror_missing.mirror_valid = vec![false; count];
    mirror_missing.mirror_readable = vec![false; count];
    let mut mirror_corrupt = Damage::healthy(count);
    mirror_corrupt.mirror_valid = vec![false; count];
    let mut mixed = Damage::healthy(count);
    for index in 0..count {
        if index == 0 || index + 1 == count {
            mixed.mirror_valid[index] = false;
            mixed.mirror_readable[index] = false;
        } else {
            mixed.primary_present[index] = false;
            mixed.primary_valid[index] = false;
            mixed.primary_readable[index] = false;
        }
    }
    [mirror_missing, mirror_corrupt, mixed]
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Recover> {
    let sizes = fixture::sizes(f);
    let names = fixture::object_names(f);
    let external = fixture::external_bytes(f);
    let mut total = Recover {
        cases: 0,
        created: 0,
        repaired_primary: 0,
        repaired_mirror: 0,
        written: 0,
        primary_read: 0,
        mirror_read: 0,
        passes: 0,
    };
    for (index, damage) in cases().into_iter().enumerate() {
        let label = format!("mirror-recover-{index}");
        let (root, dir, mirror) = fixture::fresh(run, f, &label)?;
        complete(run, &root, &dir, &mirror, f, &format!("{label}-seed.log"))?;
        for (position, name) in names.iter().enumerate() {
            if !damage.primary_present[position] {
                fixture::remove(&dir, name)?;
            } else if !damage.primary_valid[position] {
                fixture::corrupt(&dir, name)?;
            }
            if !damage.mirror_present[position] {
                fixture::remove(&mirror, name)?;
            } else if !damage.mirror_valid[position] {
                if damage.mirror_readable[position] {
                    fixture::corrupt(&mirror, name)?;
                } else {
                    fixture::truncate_half(&mirror, name)?;
                }
            }
        }
        let expected = damage.total(&sizes);
        let server = Host::mirrored(
            run,
            &root,
            f.store,
            Path::new(&dir),
            policy(REPEAT_MS),
            MirrorBinding {
                dir: Path::new(&mirror),
                options: no_cap(REPEAT_MS),
            },
            &format!("{label}.log"),
        )?;
        let mut peer = server.connect()?;
        let status = fixture::wait_complete(&mut peer, f.store, evidence::SEALED)?;
        let extra = status
            .passes
            .checked_sub(1)
            .ok_or_else(|| super::invalid("a recovery bind reported no complete sweep"))?;
        let repeated = external
            .checked_mul(extra)
            .ok_or_else(|| super::invalid("the repeated recovery reads overflowed"))?;
        ensure(
            status.created == expected.created
                && status.repaired_primary == expected.repaired_primary
                && status.repaired_mirror == expected.repaired_mirror
                && status.written_bytes == expected.written_bytes
                && status.primary_read_bytes == expected.primary_read_bytes + repeated
                && status.mirror_read_bytes == expected.mirror_read_bytes + repeated
                && status.checked_ranges == evidence::SEALED_RANGES * status.passes,
            "a sweep did not renew exactly the damaged copies",
        )?;
        ensure(
            fixture::matches(f, &mirror)?,
            "the renewed mirror differs from the immutable objects",
        )?;
        ensure(
            fixture::matches(f, &dir)?,
            "the renewed primary differs from the immutable objects",
        )?;
        server.finish(run)?;
        total.cases += 1;
        total.created += status.created;
        total.repaired_primary += status.repaired_primary;
        total.repaired_mirror += status.repaired_mirror;
        total.written += status.written_bytes;
        total.primary_read += status.primary_read_bytes;
        total.mirror_read += status.mirror_read_bytes;
        total.passes += status.passes;
    }
    Ok(total)
}

/// Prepare a complete mirror copy of one private routed pair.
pub(super) fn complete(
    run: &mut Run<'_>,
    root: &str,
    dir: &str,
    mirror: &str,
    f: &Fixture,
    log: &str,
) -> Result<()> {
    let server = Host::mirrored(
        run,
        root,
        f.store,
        Path::new(dir),
        policy(REPEAT_MS),
        MirrorBinding {
            dir: Path::new(mirror),
            options: no_cap(REPEAT_MS),
        },
        log,
    )?;
    let mut peer = server.connect()?;
    let status = fixture::wait_complete(&mut peer, f.store, evidence::SEALED)?;
    ensure(
        status.created == evidence::SEALED_RANGES && !status.pending,
        "the seed mirror did not copy the whole prefix",
    )?;
    server.finish(run)
}
