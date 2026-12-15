//! Offline `repair-code`: bounded pages, one target group verified and rewritten,
//! two donors read exactly once, a healthy scrub, and a verified legacy source.
use super::health::Health;
use super::{Fixture, Result, Run, ensure, evidence, fixture, tier_code};

pub(super) struct Repaired {
    pub pages: u64,
    pub group: u8,
    pub withhold: u8,
    pub created: u64,
    pub written: u64,
    pub readback: u64,
    pub read: u64,
    pub pairs: u64,
    pub rejections: u64,
    pub scrub_reads: u64,
    pub scrub_written: u64,
    pub rechecks: u64,
    pub recheck_written: u64,
    pub source_created: u64,
    pub source_repaired: u64,
    pub source_bytes: u64,
    pub source_written: u64,
    pub refusals: u64,
}

fn role_path(f: &Fixture, dir: &str, index: usize, role: u8) -> Result<std::path::PathBuf> {
    let name = fixture::names(f)[index].clone();
    let digest = fixture::digest(&name)?;
    Ok(fixture::slot_path(dir, tier_code::role_slot(&digest, role)).join(fixture::shard(&name)?))
}

fn target_page(group: u8, withhold: u8) -> Vec<String> {
    vec![
        "--group".into(),
        group.to_string(),
        "--withhold".into(),
        withhold.to_string(),
    ]
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, live: &Health) -> Result<Repaired> {
    let (root, dir) = fixture::fresh(run, &live.root, &live.dir, "code-repair")?;
    let shard = fixture::shard_bytes(f);
    let h: u64 = shard.iter().sum();
    let objects = evidence::SEALED_RANGES;
    let (group, withhold) = (0u8, 1u8);
    for index in 0..objects as usize {
        std::fs::remove_file(fixture::group_path(f, &dir, index, group)?)?;
    }
    let before = fixture::marks(&dir)?;
    let mut pages = 1;
    let page = fixture::repair(run, f, &root, &dir, target_page(group, withhold))?;
    ensure(
        page.group == Some(group)
            && page.withhold == Some(withhold)
            && page.after == 0
            && page.through == evidence::SEALED
            && page.next.is_none()
            && page.scanned_ranges == objects
            && page.shard_bytes == h
            && page.source_read_bytes == 0
            && page.pair_checks == objects
            && page.pair_rejections == 0
            && page.created_total() == objects
            && page.repaired_total() == 0
            && page.written_bytes_total() == h
            && page.readback_bytes_total() == h
            && page.read_bytes_total() == 2 * h,
        "an empty target with one withheld group did not read two donors once and rewrite the target",
    )?;
    // Only the deleted target pieces were created; every donor kept its bytes.
    let after = fixture::marks(&dir)?;
    ensure(
        after.len() as u64 == before.len() as u64 + page.created_total()
            && after.len() as u64 == fixture::shards(f),
        "a coded repair page added or removed an unexpected shard",
    )?;
    for (key, mark) in &before {
        if key.0 / 2 == group {
            continue;
        }
        ensure(
            after.get(key) == Some(mark),
            "a coded repair page rewrote a donor shard",
        )?;
    }
    for (slot, name) in after.keys() {
        if *slot / 2 != group {
            continue;
        }
        ensure(
            !before.contains_key(&(*slot, name.clone())),
            "a deleted target shard was not the one this page created",
        )?;
    }
    fixture::verify(f, &dir)?;

    let before = fixture::marks(&dir)?;
    pages += 1;
    let repeat = fixture::repair(run, f, &root, &dir, target_page(group, withhold))?;
    ensure(
        fixture::untouched(&before, &fixture::marks(&dir)?)
            && repeat.created_total() == 0
            && repeat.written_bytes_total() == 0
            && repeat.readback_bytes_total() == 0
            && repeat.read_bytes_total() == 2 * h
            && repeat.pair_checks == objects
            && repeat.pair_rejections == 0,
        "a healthy target recheck rewrote a shard",
    )?;
    let mut rechecks = 1;
    let mut recheck_written = repeat.written_bytes_total();

    let before = fixture::marks(&dir)?;
    pages += 1;
    let scrub = fixture::repair(run, f, &root, &dir, vec!["--ranges".into(), "4".into()])?;
    ensure(
        fixture::untouched(&before, &fixture::marks(&dir)?)
            && scrub.group.is_none()
            && scrub.withhold.is_none()
            && scrub.scanned_ranges == objects
            && scrub.created_total() == 0
            && scrub.written_bytes_total() == 0
            && scrub.readback_bytes_total() == 0
            && scrub.read_bytes_total() == h * u64::from(tier_code::ROLES)
            && scrub.pair_rejections == 0
            && (objects..=6 * objects).contains(&scrub.pair_checks),
        "a healthy full scrub did not verify all four shards without rewriting",
    )?;
    rechecks += 1;
    recheck_written += scrub.written_bytes_total();

    // A verified legacy source repairs every damaged piece of the page.
    let (source_root, source_dir) = fixture::fresh(run, &live.root, &live.dir, "code-source")?;
    for role in [2u8, 3] {
        std::fs::remove_file(role_path(f, &source_dir, 1, role)?)?;
    }
    let damaged = role_path(f, &source_dir, 2, 0)?;
    let mut bytes = std::fs::read(&damaged)?;
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    std::fs::write(&damaged, bytes)?;
    pages += 1;
    let seed = fixture::repair(
        run,
        f,
        &source_root,
        &source_dir,
        vec!["--source-dir".into(), f.dir.clone()],
    )?;
    ensure(
        seed.group.is_none()
            && seed.withhold.is_none()
            && seed.source_read_bytes == f.inventory.object_bytes
            && seed.created_total() == 2
            && seed.repaired_total() == 1
            && seed.written_bytes_total() == 2 * shard[1] + shard[2]
            && seed.readback_bytes_total() == seed.written_bytes_total(),
        "a verified legacy source did not rebuild the damaged shards of the page",
    )?;
    fixture::verify(f, &source_dir)?;

    let mut refusals = 0;
    for (flag, value) in [
        ("--ranges", "0"),
        ("--ranges", "257"),
        ("--group", "4"),
        ("--withhold", "4"),
    ] {
        run.refused_usage(
            vec![
                "repair-code".into(),
                source_root.clone(),
                "--tier-code".into(),
                source_dir.clone(),
                flag.into(),
                value.into(),
            ],
            flag,
        )?;
        refusals += 1;
    }
    run.refused_usage(
        vec![
            "repair-code".into(),
            source_root.clone(),
            "--tier-code".into(),
            source_dir.clone(),
            "--withhold".into(),
            "1".into(),
        ],
        "--withhold",
    )?;
    refusals += 1;
    run.refused(
        vec![
            "repair-code".into(),
            source_root.clone(),
            "--tier-code".into(),
            source_dir.clone(),
            "--after".into(),
            "2".into(),
        ],
        "after must be an external range endpoint",
    )?;
    refusals += 1;
    std::fs::remove_dir_all(fixture::slot_path(&source_dir, 7))?;
    run.refused(
        vec![
            "repair-code".into(),
            source_root,
            "--tier-code".into(),
            source_dir,
            "--ranges".into(),
            "4".into(),
        ],
        "eight directories",
    )?;
    refusals += 1;

    Ok(Repaired {
        pages,
        group,
        withhold,
        created: page.created_total(),
        written: page.written_bytes_total(),
        readback: page.readback_bytes_total(),
        read: page.read_bytes_total(),
        pairs: page.pair_checks,
        rejections: page.pair_rejections,
        scrub_reads: scrub.read_bytes_total(),
        scrub_written: scrub.written_bytes_total(),
        rechecks,
        recheck_written,
        source_created: seed.created_total(),
        source_repaired: seed.repaired_total(),
        source_bytes: seed.source_read_bytes,
        source_written: seed.written_bytes_total(),
        refusals,
    })
}
