//! Bounded offline recovery: one range per page, exact endpoints, a missing
//! primary endpoint opening and the same immutable donor rule.
use super::fixture;
use super::recover::complete;
use super::{Fixture, Result, Run, ensure};
use crate::check_store::tier as evidence;
use crate::check_store::tier_mirror::Repair;

pub(super) struct RepairFacts {
    pub pages: u64,
    pub checked: u64,
    pub created: u64,
    pub repaired_primary: u64,
    pub repaired_mirror: u64,
    pub written: u64,
    pub primary_read: u64,
    pub mirror_read: u64,
    pub finished: u64,
    pub usage_refusals: u64,
    pub missing_written: u64,
    pub missing_primary_read: u64,
    pub missing_mirror_read: u64,
    pub wide_checked: u64,
    pub wide_written: u64,
    pub wide_primary_read: u64,
    pub wide_mirror_read: u64,
}

fn page(
    run: &mut Run<'_>,
    root: &str,
    dir: &str,
    mirror: &str,
    ranges: Option<&str>,
    after: Option<u64>,
) -> Result<Repair> {
    let mut args = vec![
        "repair-tier".into(),
        root.into(),
        "--tier-dir".into(),
        dir.into(),
        "--mirror-dir".into(),
        mirror.into(),
    ];
    if let Some(ranges) = ranges {
        args.push("--ranges".into());
        args.push(ranges.into());
    }
    if let Some(after) = after {
        args.push("--after".into());
        args.push(after.to_string());
    }
    Repair::parse(run.cmd(args)?.0)
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<RepairFacts> {
    let sizes = fixture::sizes(f);
    let names = fixture::object_names(f);
    let (root, dir, mirror) = fixture::fresh(run, f, "mirror-repair")?;
    complete(run, &root, &dir, &mirror, f, "mirror-repair-seed.log")?;
    for name in &names {
        fixture::corrupt(&dir, name)?;
    }

    let mut after = 0u64;
    let mut facts = RepairFacts {
        pages: 0,
        checked: 0,
        created: 0,
        repaired_primary: 0,
        repaired_mirror: 0,
        written: 0,
        primary_read: 0,
        mirror_read: 0,
        finished: 0,
        usage_refusals: 0,
        missing_written: 0,
        missing_primary_read: 0,
        missing_mirror_read: 0,
        wide_checked: 0,
        wide_written: 0,
        wide_primary_read: 0,
        wide_mirror_read: 0,
    };
    for (index, size) in sizes.iter().enumerate() {
        let repair = page(
            run,
            &root,
            &dir,
            &mirror,
            Some("1"),
            (index > 0).then_some(after),
        )?;
        fixture::check_page(f, &repair)?;
        let through = after + evidence::ROWS as u64;
        let next = if index + 1 == sizes.len() {
            None
        } else {
            Some(through)
        };
        ensure(
            repair.after == after
                && repair.through == through
                && repair.next == next
                && repair.checked_ranges == 1
                && repair.created == 0
                && repair.repaired_primary == 1
                && repair.repaired_mirror == 0
                && repair.written_bytes == *size
                && repair.primary_read_bytes == size * 2
                && repair.mirror_read_bytes == *size,
            "a one-range page did not repair exactly its damaged primary",
        )?;
        facts.pages += 1;
        facts.checked += repair.checked_ranges;
        facts.created += repair.created;
        facts.repaired_primary += repair.repaired_primary;
        facts.repaired_mirror += repair.repaired_mirror;
        facts.written += repair.written_bytes;
        facts.primary_read += repair.primary_read_bytes;
        facts.mirror_read += repair.mirror_read_bytes;
        facts.finished += u64::from(repair.next.is_none());
        after = repair.through;
    }
    ensure(
        after == evidence::SEALED,
        "the paged repair did not finish at the external prefix",
    )?;
    ensure(
        fixture::matches(f, &mirror)?,
        "the paged repair changed the mirror objects",
    )?;
    ensure(
        fixture::matches(f, &dir)?,
        "the paged repair changed the primary objects",
    )?;

    // A wider page checks two whole ranges and continues at its endpoint.
    let (wide_root, wide_dir, wide_mirror) = fixture::fresh(run, f, "mirror-repair-wide")?;
    complete(
        run,
        &wide_root,
        &wide_dir,
        &wide_mirror,
        f,
        "mirror-repair-wide-seed.log",
    )?;
    for name in &names {
        fixture::corrupt(&wide_dir, name)?;
    }
    let wide = page(run, &wide_root, &wide_dir, &wide_mirror, Some("2"), None)?;
    fixture::check_page(f, &wide)?;
    let two = fixture::first_two(f);
    ensure(
        wide.after == 0
            && wide.through == evidence::ROWS as u64 * 2
            && wide.next == Some(wide.through)
            && wide.checked_ranges == 2
            && wide.repaired_primary == 2
            && wide.written_bytes == two
            && wide.primary_read_bytes == two * 2
            && wide.mirror_read_bytes == two,
        "a two-range page did not repair exactly two primaries and continue",
    )?;
    facts.wide_checked = wide.checked_ranges;
    facts.wide_written = wide.written_bytes;
    facts.wide_primary_read = wide.primary_read_bytes;
    facts.wide_mirror_read = wide.mirror_read_bytes;

    run.refused(
        vec![
            "repair-tier".into(),
            wide_root.clone(),
            "--tier-dir".into(),
            wide_dir.clone(),
            "--mirror-dir".into(),
            wide_mirror.clone(),
            "--ranges".into(),
            "1".into(),
            "--after".into(),
            "5".into(),
        ],
        "after must be an external range endpoint",
    )?;
    for ranges in ["0", "257"] {
        run.refused_usage(
            vec![
                "repair-tier".into(),
                wide_root.clone(),
                "--tier-dir".into(),
                wide_dir.clone(),
                "--mirror-dir".into(),
                wide_mirror.clone(),
                "--ranges".into(),
                ranges.into(),
            ],
            "--ranges must be 1..=256",
        )?;
        facts.usage_refusals += 1;
    }
    facts.usage_refusals += 1;

    // A missing primary endpoint must not prevent opening the store.
    let (lost_root, lost_dir, lost_mirror) = fixture::fresh(run, f, "mirror-repair-missing")?;
    complete(
        run,
        &lost_root,
        &lost_dir,
        &lost_mirror,
        f,
        "mirror-repair-missing-seed.log",
    )?;
    fixture::remove_all(f, &lost_dir)?;
    let lost = page(run, &lost_root, &lost_dir, &lost_mirror, None, None)?;
    fixture::check_page(f, &lost)?;
    let external = fixture::external_bytes(f);
    ensure(
        lost.next.is_none()
            && lost.through == evidence::SEALED
            && lost.checked_ranges == evidence::SEALED_RANGES
            && lost.repaired_primary == evidence::SEALED_RANGES
            && lost.created == 0
            && lost.repaired_mirror == 0
            && lost.written_bytes == external
            && lost.primary_read_bytes == external
            && lost.mirror_read_bytes == external,
        "a completely missing primary was not rebuilt from the verified donor",
    )?;
    ensure(
        fixture::matches(f, &lost_dir)?,
        "the missing-primary repair changed the primary objects",
    )?;
    ensure(
        fixture::matches(f, &lost_mirror)?,
        "the missing-primary repair changed the mirror objects",
    )?;
    facts.missing_written = lost.written_bytes;
    facts.missing_primary_read = lost.primary_read_bytes;
    facts.missing_mirror_read = lost.mirror_read_bytes;
    Ok(facts)
}
