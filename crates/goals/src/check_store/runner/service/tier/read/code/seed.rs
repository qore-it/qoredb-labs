//! Seeding from the legacy whole objects: `repair-code --source-dir` reads and
//! verifies every legacy primary and writes all four shards of each object.
use super::{Fixture, Result, Run, ensure, evidence, fixture, tier_code};
use std::collections::BTreeSet;

pub(super) struct Seeded {
    pub created: u64,
    pub written: u64,
    pub readback: u64,
    pub source: u64,
    pub pairs: u64,
    pub shards: u64,
    pub files: BTreeSet<(u8, String)>,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Seeded> {
    let root = fixture::store_copy(run, &f.root, "code-seed-store")?;
    let dir = fixture::slots(run, "code-seed")?;
    let shards = evidence::SEALED_RANGES * u64::from(tier_code::ROLES);
    let h: u64 = fixture::shard_bytes(f).iter().sum();
    let page = fixture::repair(
        run,
        f,
        &root,
        &dir,
        vec!["--source-dir".into(), f.dir.clone()],
    )?;
    ensure(
        page.after == 0
            && page.through == evidence::SEALED
            && page.next.is_none()
            && page.group.is_none()
            && page.withhold.is_none()
            && page.scanned_ranges == evidence::SEALED_RANGES
            && page.external_through == evidence::SEALED
            && page.external_ranges == evidence::SEALED_RANGES
            && page.external_bytes == f.inventory.object_bytes
            && page.shard_bytes == h
            && page.source_read_bytes == f.inventory.object_bytes
            && page.pair_checks == 0
            && page.pair_rejections == 0
            && page.created_total() == shards
            && page.repaired_total() == 0
            && page.written_bytes_total() == h * u64::from(tier_code::ROLES)
            && page.readback_bytes_total() == page.written_bytes_total(),
        "a verified legacy source did not seed all four shards exactly once",
    )?;
    let placement = fixture::verify(f, &dir)?;
    ensure(
        placement.shards == shards
            && placement.exact == shards
            && placement.siblings == 0
            && page.external_bytes == f.inventory.object_bytes
            && page.shard_bytes == h,
        "the coded seed does not match the independent frame inventory",
    )?;

    let before = fixture::marks(&dir)?;
    let scrub = fixture::repair(run, f, &root, &dir, vec!["--ranges".into(), "4".into()])?;
    ensure(
        fixture::untouched(&before, &fixture::marks(&dir)?)
            && scrub.group.is_none()
            && scrub.created_total() == 0
            && scrub.written_bytes_total() == 0
            && scrub.readback_bytes_total() == 0
            && scrub.read_bytes_total() == h * u64::from(tier_code::ROLES)
            && scrub.pair_rejections == 0
            && (evidence::SEALED_RANGES..=6 * evidence::SEALED_RANGES).contains(&scrub.pair_checks),
        "a healthy coded scrub rewrote a shard or skipped one",
    )?;
    Ok(Seeded {
        files: placement.files,
        created: page.created_total(),
        written: page.written_bytes_total(),
        readback: page.readback_bytes_total(),
        source: page.source_read_bytes,
        pairs: page.pair_checks,
        shards,
    })
}
