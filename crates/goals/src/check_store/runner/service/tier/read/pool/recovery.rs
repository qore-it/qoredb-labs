//! Offline `repair-pool`: bounded pages, a target-only member run, copies
//! rebuilt from a verified source, and a recheck that rewrites nothing.
use super::placement::Built;
use super::{Fixture, Result, Run, ensure, evidence, fixture, tier_pool};

pub(super) struct Recovery {
    pub pages: u64,
    pub scanned: u64,
    pub selected: u64,
    pub selected_bytes: u64,
    pub source_bytes: u64,
    pub created: u64,
    pub repaired: u64,
    pub read_bytes: u64,
    pub written: u64,
    pub readback: u64,
    pub rechecks: u64,
    pub recheck_written: u64,
    pub member: u64,
    pub member_written: u64,
    pub refusals: u64,
}

fn page(
    run: &mut Run<'_>,
    f: &Fixture,
    root: &str,
    pool: &str,
    extra: Vec<String>,
) -> Result<tier_pool::Repair> {
    let page = fixture::repair(run, f, root, pool, extra)?;
    ensure(
        page.head == evidence::SEALED
            && page.external_through == evidence::SEALED
            && page.external_ranges == evidence::SEALED_RANGES
            && page.external_bytes == f.inventory.object_bytes,
        "a repair page changed the external prefix",
    )?;
    Ok(page)
}

fn created(reply: &tier_pool::Repair) -> u64 {
    reply.members.iter().map(|member| member.created).sum()
}

fn repaired(reply: &tier_pool::Repair) -> u64 {
    reply.members.iter().map(|member| member.repaired).sum()
}

fn written(reply: &tier_pool::Repair) -> u64 {
    reply
        .members
        .iter()
        .map(|member| member.written_bytes)
        .sum()
}

fn ranges(count: u64, after: u64) -> Vec<String> {
    vec![
        "--ranges".into(),
        count.to_string(),
        "--after".into(),
        after.to_string(),
    ]
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, built: &Built) -> Result<Recovery> {
    let (root, pool) = fixture::fresh(run, &built.root, &built.pool, "pool-repair")?;
    let names = fixture::names(f);
    let sizes = fixture::sizes(f);
    let slots: Vec<[u8; 3]> = names
        .iter()
        .map(|name| fixture::slots(name))
        .collect::<Result<_>>()?;
    std::fs::remove_file(fixture::slot_path(&pool, slots[0][0]).join(&names[0]))?;
    let damaged = fixture::slot_path(&pool, slots[1][1]).join(&names[1]);
    let mut bytes = std::fs::read(&damaged)?;
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    std::fs::write(&damaged, bytes)?;

    let full = page(run, f, &root, &pool, ranges(4, 0))?;
    ensure(
        full.after == 0
            && full.through == evidence::SEALED
            && full.next.is_none()
            && full.member.is_none()
            && full.scanned_ranges == evidence::SEALED_RANGES
            && full.selected_ranges == evidence::SEALED_RANGES
            && full.selected_bytes == f.inventory.object_bytes
            && created(&full) == 1
            && repaired(&full) == 1
            && full.source_read_bytes == 0
            && written(&full) == sizes[0] + sizes[1]
            && full.read_bytes_total() == 3 * f.inventory.object_bytes - sizes[0]
            && full.readback_bytes_total() == written(&full),
        "the first page did not create one copy and repair one damaged copy",
    )?;

    fixture::verify(f, &pool)?;
    let before = fixture::marks(&pool)?;
    let recheck = page(run, f, &root, &pool, ranges(4, 0))?;
    ensure(
        fixture::untouched(&before, &fixture::marks(&pool)?)
            && created(&recheck) == 0
            && repaired(&recheck) == 0
            && written(&recheck) == 0
            && recheck.source_read_bytes == 0
            && recheck.read_bytes_total() == 3 * f.inventory.object_bytes,
        "a recheck rewrote a healthy pool",
    )?;
    let mut rechecks = 1;
    let mut recheck_written = written(&recheck);
    let mut pages = 2;

    let mut next = 0u64;
    while next < evidence::SEALED {
        let paged = page(run, f, &root, &pool, ranges(1, next))?;
        ensure(
            paged.after == next
                && paged.through == next + evidence::ROWS as u64
                && if paged.through < evidence::SEALED {
                    paged.next == Some(paged.through)
                } else {
                    paged.next.is_none()
                }
                && paged.scanned_ranges == 1
                && paged.selected_bytes == sizes[(next / evidence::FIRST) as usize]
                && paged.read_bytes_total() == 3 * paged.selected_bytes
                && written(&paged) == 0,
            "a bounded page did not continue at its own range boundary",
        )?;
        next = paged.through;
        pages += 1;
    }
    ensure(
        next == evidence::SEALED,
        "the bounded pages did not finish the external prefix",
    )?;

    let member = slots[0][0];
    let selected: Vec<_> = slots
        .iter()
        .zip(&sizes)
        .filter(|(s, _)| s.contains(&member))
        .collect();
    let selected_bytes = selected.iter().map(|(_, n)| **n).sum::<u64>();
    let member_ranges = vec![
        "--ranges".into(),
        "4".into(),
        "--member".into(),
        member.to_string(),
    ];
    let clean = page(run, f, &root, &pool, member_ranges.clone())?;
    ensure(
        clean.member == Some(member)
            && created(&clean) == 0
            && written(&clean) == 0
            && clean
                .members
                .iter()
                .enumerate()
                .all(|(slot, m)| slot as u8 == member || m.read_bytes == 0)
            && clean.scanned_ranges == evidence::SEALED_RANGES
            && clean.selected_ranges == selected.len() as u64
            && clean.selected_bytes == selected_bytes
            && clean.members[usize::from(member)].read_bytes == selected_bytes,
        "a clean target member read another body",
    )?;
    pages += 1;

    std::fs::remove_file(fixture::slot_path(&pool, member).join(&names[0]))?;
    let target = page(run, f, &root, &pool, member_ranges.clone())?;
    ensure(
        target.member == Some(member)
            && created(&target) == 1
            && target.members[usize::from(member)].created == 1
            && written(&target) == sizes[0]
            && target.selected_bytes == selected_bytes
            && target.members[usize::from(slots[0][1])].read_bytes == sizes[0]
            && target.members[usize::from(member)].read_bytes == selected_bytes - sizes[0]
            && target.read_bytes_total() == selected_bytes
            && target.readback_bytes_total() == sizes[0],
        "a damaged target member was not rebuilt from an on-route copy",
    )?;
    let member_written = written(&target);
    pages += 1;

    fixture::verify(f, &pool)?;
    let before = fixture::marks(&pool)?;
    let again = page(run, f, &root, &pool, member_ranges)?;
    ensure(
        fixture::untouched(&before, &fixture::marks(&pool)?) && written(&again) == 0,
        "a member recheck rewrote a healthy copy",
    )?;
    recheck_written += written(&again);
    pages += 1;

    let (root, source_pool) = fixture::fresh(run, &built.root, &built.pool, "pool-rebuild")?;
    for slot in slots[2] {
        std::fs::remove_file(fixture::slot_path(&source_pool, slot).join(&names[2]))?;
    }
    let seed = page(
        run,
        f,
        &root,
        &source_pool,
        vec![
            "--ranges".into(),
            "4".into(),
            "--source-dir".into(),
            f.dir.clone(),
        ],
    )?;
    ensure(
        created(&seed) == u64::from(tier_pool::REPLICAS)
            && repaired(&seed) == 0
            && seed.source_read_bytes == f.inventory.object_bytes
            && seed.read_bytes_total() == 3 * (f.inventory.object_bytes - sizes[2])
            && seed.readback_bytes_total() == written(&seed)
            && written(&seed) == sizes[2] * u64::from(tier_pool::REPLICAS),
        "a verified source did not rebuild the object with no surviving copy",
    )?;
    pages += 1;
    fixture::verify(f, &source_pool)?;
    let before = fixture::marks(&source_pool)?;
    let rebuilt_recheck = page(run, f, &root, &source_pool, ranges(4, 0))?;
    ensure(
        fixture::untouched(&before, &fixture::marks(&source_pool)?)
            && created(&rebuilt_recheck) == 0
            && written(&rebuilt_recheck) == 0,
        "a rebuilt copy was rewritten by the next page",
    )?;
    rechecks += 1;
    recheck_written += written(&rebuilt_recheck);
    pages += 1;

    let mut refusals = 0;
    for (flag, value) in [
        ("--ranges", "0"),
        ("--ranges", "257"),
        ("--member", "8"),
        ("--after", "2"),
    ] {
        let args = vec![
            "repair-pool".into(),
            root.clone(),
            "--tier-pool".into(),
            source_pool.clone(),
            flag.into(),
            value.into(),
        ];
        if flag == "--after" {
            run.refused(args, "after must be an external range endpoint")?;
        } else {
            run.refused_usage(args, flag)?;
        }
        refusals += 1;
    }
    std::fs::remove_dir_all(fixture::slot_path(&source_pool, 7))?;
    run.refused(
        vec![
            "repair-pool".into(),
            root,
            "--tier-pool".into(),
            source_pool,
            "--ranges".into(),
            "4".into(),
        ],
        "pool repair requires all eight directories",
    )?;
    refusals += 1;

    Ok(Recovery {
        pages,
        scanned: full.scanned_ranges,
        selected: full.selected_ranges,
        selected_bytes: full.selected_bytes,
        source_bytes: seed.source_read_bytes,
        created: created(&full) + created(&seed),
        repaired: repaired(&full),
        read_bytes: full.read_bytes_total() + seed.read_bytes_total(),
        written: written(&full) + written(&seed),
        readback: full.readback_bytes_total() + seed.readback_bytes_total(),
        rechecks,
        recheck_written,
        member: u64::from(member),
        member_written,
        refusals,
    })
}
