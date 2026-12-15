//! Balanced member repair: prior donor loads steer only assigned slots, every
//! body read is charged and a page with no verified donor fails closed.
use super::placement::Built;
use super::{Fixture, Result, Run, ensure, fixture, invalid, tier_pool};
use crate::check_store::donors as evidence;
use crate::check_store::process::sha256_file;
use crate::check_store::tier::SEALED;

pub(in crate::check_store) const CHECKS: &[&str] = evidence::CHECKS;

pub(super) struct Facts {
    member: u8,
    first: u8,
    second: u8,
    lost: u64,
    selected: u64,
    selected_bytes: u64,
    balanced_bytes: u64,
    balanced_skipped: u64,
    default_bytes: u64,
    unassigned: u64,
}

fn args(member: u8) -> Vec<String> {
    vec![
        "--ranges".into(),
        "4".into(),
        "--member".into(),
        member.to_string(),
    ]
}

fn lost_copy(pool: &str, slot: u8, name: &str) -> Result<()> {
    std::fs::remove_file(fixture::slot_path(pool, slot).join(name))?;
    Ok(())
}

fn corrupt_copy(pool: &str, slot: u8, name: &str) -> Result<u64> {
    let path = fixture::slot_path(pool, slot).join(name);
    let mut bytes = std::fs::read(&path)?;
    ensure(!bytes.is_empty(), "cannot corrupt an empty donor body")?;
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    std::fs::write(&path, bytes)?;
    Ok(std::fs::metadata(path)?.len())
}

fn read(page: &tier_pool::Repair, slot: u8) -> u64 {
    page.members[usize::from(slot)].read_bytes
}

fn unassigned(page: &tier_pool::Repair, assigned: [u8; 3]) -> u64 {
    page.members
        .iter()
        .enumerate()
        .filter(|(slot, _)| !assigned.contains(&(*slot as u8)))
        .map(|(_, member)| member.read_bytes)
        .sum()
}

fn load(loads: [u64; 8]) -> String {
    loads
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn verify_page(
    f: &Fixture,
    pool: &str,
    page: &tier_pool::Repair,
    donor: u8,
    bad: Option<u8>,
) -> Result<()> {
    let names = fixture::names(f);
    let member = fixture::slots(&names[0])?[0];
    let lost = fixture::size(f, 0);
    let (ranges, bytes, name, _, _) = selected(f, member)?;
    let mut expected = [tier_pool::Member::default(); 8];
    expected[usize::from(member)] = tier_pool::Member {
        checked: ranges,
        missing: 1,
        created: 1,
        read_bytes: bytes - lost,
        written_bytes: lost,
        readback_bytes: lost,
        ..Default::default()
    };
    for source in [Some(donor), bad].into_iter().flatten() {
        expected[usize::from(source)] = tier_pool::Member {
            checked: 1,
            damaged: u64::from(bad == Some(source)),
            read_bytes: lost,
            ..Default::default()
        };
    }
    let (digest, len) = sha256_file(&fixture::slot_path(pool, member).join(&name))?;
    ensure(
        page.member == Some(member)
            && page.head == SEALED
            && page.external_through == SEALED
            && page.external_bytes == f.inventory.object_bytes
            && page.external_ranges == f.inventory.ranges
            && page.after == 0
            && page.through == SEALED
            && page.next.is_none()
            && page.scanned_ranges == f.inventory.ranges
            && page.selected_ranges == ranges
            && page.selected_bytes == bytes
            && page.source_read_bytes == 0
            && page.members == expected
            && name == format!("{digest}.qpk")
            && len == lost,
        "repaired bytes or assigned helper charges disagree with the inventory",
    )
}

fn selected(f: &Fixture, member: u8) -> Result<(u64, u64, String, u8, u8)> {
    let names = fixture::names(f);
    let sizes = fixture::sizes(f);
    let slots = fixture::slots(&names[0])?;
    ensure(
        slots[0] == member,
        "the chosen target is not the first assigned slot",
    )?;
    let mut ranges = 0;
    let mut bytes = 0;
    for (index, slot) in names
        .iter()
        .map(|name| fixture::slots(name))
        .collect::<Result<Vec<_>>>()?
        .iter()
        .enumerate()
    {
        if slot.contains(&member) {
            ranges += 1;
            bytes += sizes[index];
        }
    }
    Ok((ranges, bytes, names[0].clone(), slots[1], slots[2]))
}

/// An unloaded balanced page and the unchanged default selector.
pub(super) fn balanced(run: &mut Run<'_>, f: &Fixture, built: &Built) -> Result<Facts> {
    let names = fixture::names(f);
    let sizes = fixture::sizes(f);
    let slots = fixture::slots(&names[0])?;
    let member = slots[0];
    let (ranges, selected_bytes, name, first, second) = selected(f, member)?;
    let lost = sizes[0];

    let (root, pool) = fixture::fresh(run, &built.root, &built.pool, "pool-donors")?;
    lost_copy(&pool, member, &name)?;
    let (page, loads) = fixture::repair_balanced(run, f, &root, &pool, args(member))?;
    verify_page(f, &pool, &page, first, None)?;
    let mut expected_load = [0u64; 8];
    expected_load[usize::from(first)] = lost;
    ensure(
        loads == expected_load,
        "an unloaded balanced page did not prefer the first placed donor",
    )?;
    let mut unassigned_reads = unassigned(&page, [member, first, second]);

    let (root, pool) = fixture::fresh(run, &built.root, &built.pool, "pool-donors-first")?;
    lost_copy(&pool, member, &name)?;
    let default = fixture::repair(run, f, &root, &pool, args(member))?;
    verify_page(f, &pool, &default, first, None)?;
    unassigned_reads += unassigned(&default, [member, first, second]);

    Ok(Facts {
        member,
        first,
        second,
        lost,
        selected: ranges,
        selected_bytes,
        balanced_bytes: read(&page, first),
        balanced_skipped: read(&page, second),
        default_bytes: read(&default, first),
        unassigned: unassigned_reads,
    })
}

/// Force the second helper, then carry the updated loads into a damaged read.
pub(super) fn forced(
    run: &mut Run<'_>,
    f: &Fixture,
    built: &Built,
    facts: &Facts,
) -> Result<evidence::Observation> {
    let name = fixture::names(f)[0].clone();
    let slots = fixture::slots(&name)?;
    ensure(
        slots[0] == facts.member && slots[1] == facts.first && slots[2] == facts.second,
        "the donor placement changed between pages",
    )?;
    let mut loads = [0u64; 8];
    loads[usize::from(facts.first)] = facts.lost + 1;
    let mut extra = args(facts.member);
    extra.extend(["--donor-load".into(), load(loads)]);

    let (root, pool) = fixture::fresh(run, &built.root, &built.pool, "pool-donors-second")?;
    lost_copy(&pool, facts.member, &name)?;
    let (second_page, second_load) = fixture::repair_balanced(run, f, &root, &pool, extra.clone())?;
    verify_page(f, &pool, &second_page, facts.second, None)?;
    let mut expected = [0u64; 8];
    expected[usize::from(facts.first)] = facts.lost + 1;
    expected[usize::from(facts.second)] = facts.lost;
    ensure(
        second_load == expected,
        "the prior load did not force the second assigned donor",
    )?;
    let mut unassigned_reads = facts.unassigned;
    unassigned_reads += unassigned(&second_page, [facts.member, facts.first, facts.second]);

    lost_copy(&pool, facts.member, &name)?;
    ensure(
        corrupt_copy(&pool, facts.second, &name)? == facts.lost,
        "corrupting the donor changed its length",
    )?;
    let mut extra = args(facts.member);
    extra.extend(["--donor-load".into(), load(second_load)]);
    let (bad_page, bad_load) = fixture::repair_balanced(run, f, &root, &pool, extra)?;
    verify_page(f, &pool, &bad_page, facts.first, Some(facts.second))?;
    ensure(
        bad_load[usize::from(facts.first)] == 2 * facts.lost + 1
            && bad_load[usize::from(facts.second)] == 2 * facts.lost
            && bad_load.iter().enumerate().all(|(slot, bytes)| {
                slot == usize::from(facts.first) || slot == usize::from(facts.second) || *bytes == 0
            }),
        "a bad donor body was not charged before failing over",
    )?;
    unassigned_reads += unassigned(&bad_page, [facts.member, facts.first, facts.second]);

    lost_copy(&pool, facts.member, &name)?;
    lost_copy(&pool, facts.first, &name)?;
    lost_copy(&pool, facts.second, &name)?;
    run.refused(
        vec![
            "repair-pool".into(),
            root,
            "--tier-pool".into(),
            pool,
            "--ranges".into(),
            "4".into(),
            "--member".into(),
            facts.member.to_string(),
            "--donors".into(),
            "balanced".into(),
        ],
        "no verified donor for pool repair",
    )?;

    let (root, pool) = fixture::fresh(run, &built.root, &built.pool, "pool-donors-refuse")?;
    let base = vec![
        "repair-pool".into(),
        root,
        "--tier-pool".into(),
        pool,
        "--ranges".into(),
        "4".into(),
    ];
    let mut scrub = base.clone();
    scrub.extend([
        "--donors".into(),
        "balanced".into(),
        "--donor-load".into(),
        load(loads),
    ]);
    run.refused_usage(scrub, "--donors requires --member")?;
    let mut unlabelled = base;
    unlabelled.extend(["--donor-load".into(), load(loads)]);
    run.refused_usage(
        unlabelled,
        "--donor-load requires an explicit --donors balanced",
    )?;

    let digest_prefixes = fixture::names(f)
        .iter()
        .map(|name| {
            let digest = fixture::digest(name)?;
            Ok([digest[0], digest[1]])
        })
        .collect::<Result<Vec<_>>>()?
        .try_into()
        .map_err(|_| invalid("expected four pool objects"))?;
    Ok(evidence::Observation {
        digest_prefixes,
        member: facts.member,
        selected_ranges: facts.selected,
        selected_bytes: facts.selected_bytes,
        lost_bytes: facts.lost,
        first_donor: facts.first,
        second_donor: facts.second,
        balanced_donor: facts.first,
        balanced_bytes: facts.balanced_bytes,
        default_donor: facts.first,
        default_bytes: facts.default_bytes,
        donor_load: bad_load,
        second_selected: facts.second,
        second_bytes: read(&second_page, facts.second),
        skipped_bytes: facts.balanced_skipped + read(&second_page, facts.first),
        bad_donor: facts.second,
        bad_bytes: read(&bad_page, facts.second),
        failover_donor: facts.first,
        failover_bytes: read(&bad_page, facts.first),
        unassigned_reads,
        refusals: 3,
    })
}
