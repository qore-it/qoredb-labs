//! Checked capsule append, transition proof against old pages/front and full audit.
use super::access::{read_capsule, read_perm, read_recent};
use super::codec::{CAPSULE, Capsule, Id, RECENT_SLOTS, SECTOR};
use super::map::Map;
use super::root::{Meter, Root, digest, seals};
use super::route::{Target, region_of};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::os::unix::fs::FileExt;

pub(super) fn append_checked(
    cold: &std::path::Path,
    root: &Root,
    next: &mut Root,
    c: &Capsule,
    m: &mut Meter,
) -> super::root::Result<()> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(cold.join("capsules.bin"))
        .map_err(|_| "miss-caps")?;
    let extent = file.metadata().map_err(|_| "miss-caps")?.len();
    let end = c.position.checked_mul(CAPSULE as u64).ok_or("ord-wrap")?;
    if extent < root.capsule_len || end != root.capsule_len + CAPSULE as u64 {
        return Err("capsule gap");
    }
    let start = root.capsule_len / SECTOR as u64 * SECTOR as u64;
    let tail = (root.capsule_len - start) as usize;
    let mut want = vec![0u8; tail];
    if tail != 0 {
        file.read_exact_at(&mut want, start)
            .map_err(|_| "trunc-caps")?;
        m.update_read += tail as u64;
        if next.seals.pop() != Some(digest(&want)) {
            return Err("stale capsule seal");
        }
    }
    want.extend_from_slice(&c.encode());
    file.write_all_at(&want[tail..], root.capsule_len)
        .map_err(|_| "capsule write")?;
    file.set_len(end).map_err(|_| "capsule trim")?;
    file.sync_all().map_err(|_| "capsule sync")?;
    m.capsule_write += CAPSULE as u64;
    m.capsule_write_calls += 1;
    let mut got = vec![0u8; want.len()];
    file.read_exact_at(&mut got, start)
        .map_err(|_| "trunc-caps")?;
    m.verify_read += got.len() as u64;
    if got != want {
        return Err("wrong-caps");
    }
    next.seals.extend(seals(&got));
    next.capsule_len = end;
    Ok(())
}

fn verify_target_pages(
    root: &Root,
    cold: &std::path::Path,
    target: &Target,
    old: &BTreeMap<Id, u64>,
    route: &super::route::RegionRoute,
    m: &mut Meter,
    perm_seen: &mut BTreeSet<Id>,
) -> super::root::Result<()> {
    let map = route.map()?;
    let region = route.id;
    match target {
        Target::Recent { page } => {
            root.recent_page(*page)?;
        }
        Target::Perm { pages, pilot } => {
            if pages.is_empty() {
                return Err("target pages");
            }
            let pilot = if pages.len() > 1 {
                let p = Map::decode(pilot).map_err(|_| "bad pilot")?;
                if p.runs() as usize != pages.len() {
                    return Err("pilot runs");
                }
                Some(p)
            } else {
                if !pilot.is_empty() {
                    return Err("extra pilot");
                }
                None
            };
            for (local, page) in pages.iter().enumerate() {
                let desc = root.perm.get(*page as usize).ok_or("missing-target")?;
                let (page, _) = read_perm(cold, desc, m)?;
                for (name, ordinal) in page.entries {
                    if region_of(&name) != region {
                        return Err("foreign target");
                    }
                    if pilot.as_ref().is_some_and(|p| p.get(&name) != local as u8) {
                        return Err("pilot misroute");
                    }
                    if old.get(&name) != Some(&ordinal) {
                        return Err("invented member");
                    }
                    if route.trail(&map, &name)?.0 != *target {
                        return Err("misroute");
                    }
                    if !perm_seen.insert(name) {
                        return Err("duplicate perm member");
                    }
                }
            }
        }
    }
    Ok(())
}

fn target_contains(
    root: &Root,
    cold: &std::path::Path,
    target: &Target,
    name: &Id,
    ordinal: u64,
    m: &mut Meter,
) -> super::root::Result<bool> {
    match target {
        Target::Recent { page } => {
            let desc = root.recent_page(*page)?;
            let (page, _) = read_recent(cold, desc, m)?;
            Ok(page
                .find(name)
                .is_some_and(|slot| desc.base + slot as u64 + 1 == ordinal))
        }
        Target::Perm { pages, pilot } => {
            let local = if pages.len() == 1 {
                0
            } else {
                let map = Map::decode(pilot).map_err(|_| "bad pilot")?;
                if map.runs() as usize != pages.len() {
                    return Err("pilot runs");
                }
                usize::from(map.get(name))
            };
            let page = *pages.get(local).ok_or("pilot label")?;
            let desc = root.perm.get(page as usize).ok_or("missing-target")?;
            let (page, _) = read_perm(cold, desc, m)?;
            Ok(page.find(name) == Some(ordinal))
        }
    }
}

fn old_members(
    root: &Root,
    cold: &std::path::Path,
    m: &mut Meter,
) -> super::root::Result<BTreeMap<Id, u64>> {
    let mut out = BTreeMap::new();
    let mut names = BTreeMap::new();
    let mut add = |name: Id, ordinal: u64| -> super::root::Result<()> {
        if let Some(old) = out.get(&name) {
            if *old != ordinal {
                return Err("duplicate old member");
            }
            return Ok(());
        }
        if let Some(prev) = names.insert(ordinal, name)
            && prev != name
        {
            return Err("duplicate old ordinal");
        }
        out.insert(name, ordinal);
        Ok(())
    };
    for desc in &root.recent {
        let (page, _) = read_recent(cold, desc, m)?;
        for (slot, name) in page.names.iter().enumerate() {
            add(*name, desc.base + slot as u64 + 1)?;
        }
    }
    for desc in &root.perm {
        let (page, _) = read_perm(cold, desc, m)?;
        for (name, ordinal) in page.entries {
            add(name, ordinal)?;
        }
    }
    for cap in &root.front {
        add(cap.name, cap.position)?;
    }
    Ok(out)
}

pub(super) fn validate_transition(
    before: &Root,
    after: &Root,
    cold: &std::path::Path,
    m: &mut Meter,
) -> super::root::Result<()> {
    if before.ids != after.ids
        || after.coverage()? != before.coverage()?
        || after.capsule_len != before.capsule_len
        || after.seals != before.seals
        || !after.front.is_empty()
        || after.perm.len() < before.perm.len()
    {
        return Err("wrong predecessor");
    }
    let first = m.page_read_sectors;
    if after.recent.len() > u16::MAX as usize || after.perm.len() > u16::MAX as usize {
        return Err("page capacity");
    }
    after.check_directory()?;
    for c in &before.front {
        if read_capsule(cold, before, c.position, m)?.0 != *c {
            return Err("front mismatch");
        }
    }
    for (i, old) in before.recent.iter().enumerate() {
        let Some(new) = after.recent.iter().find(|d| d.base == old.base) else {
            if !before.front.is_empty() || before.through - old.base < RECENT_SLOTS as u64 {
                return Err("early retirement");
            }
            continue;
        };
        if old == new {
            continue;
        }
        if i + 1 != before.recent.len() {
            return Err("off-path recent");
        }
        let (old_page, _) = read_recent(cold, old, m)?;
        let (new_page, _) = read_recent(cold, new, m)?;
        if new_page.names.len() < old_page.names.len()
            || new_page.names[..old_page.names.len()] != old_page.names[..]
        {
            return Err("recent extension");
        }
    }
    if after.perm[..before.perm.len()] != before.perm[..] {
        return Err("perm changed");
    }
    for old in &before.regions {
        let leaves = after.route(old.id)?.leaves();
        for prior in old.leaves() {
            if matches!(prior, Target::Perm { .. }) && !leaves.contains(&prior) {
                return Err("settled route changed");
            }
        }
    }
    let old = old_members(before, cold, m)?;
    if old.len() as u64 != before.coverage()? {
        return Err("old coverage");
    }
    for desc in &after.recent {
        if desc.base < before.through && !before.recent.iter().any(|d| d.base == desc.base) {
            return Err("resurrected page");
        }
        let (page, _) = read_recent(cold, desc, m)?;
        if page.names.len() as u64 != (after.through - desc.base).min(RECENT_SLOTS as u64) {
            return Err("recent coverage");
        }
        for (slot, name) in page.names.iter().enumerate() {
            let ordinal = desc.base + slot as u64 + 1;
            if old.get(name) != Some(&ordinal) {
                return Err("invented member");
            }
        }
    }
    let mut stored = 0;
    for desc in &after.perm {
        let (page, _) = read_perm(cold, desc, m)?;
        stored += page.entries.len();
        for (name, ordinal) in page.entries {
            if old.get(&name) != Some(&ordinal) {
                return Err("invented member");
            }
        }
    }
    let mut perm_seen = BTreeSet::new();
    let mut resolved = BTreeSet::new();
    for region in &after.regions {
        let map = region.map()?;
        for target in region.leaves() {
            verify_target_pages(after, cold, &target, &old, region, m, &mut perm_seen)?;
        }
        for (name, ordinal) in old.iter().filter(|(n, _)| region_of(n) == region.id) {
            let (target, _) = region.trail(&map, name)?;
            if !target_contains(after, cold, &target, name, *ordinal, m)? {
                return Err("omitted old member");
            }
            resolved.insert(*name);
        }
    }
    if resolved.len() != old.len() {
        return Err("missing-route");
    }
    if perm_seen.len() != stored {
        return Err("unselected perm");
    }
    m.verify_read += (m.page_read_sectors - first) * SECTOR as u64;
    Ok(())
}

pub(super) fn validate_files(
    root: &Root,
    cold: &std::path::Path,
    ordered: &[Capsule],
    m: &mut Meter,
) -> super::root::Result<()> {
    if !root.front.is_empty() {
        return Err("front pending");
    }
    let coverage = root.coverage()?;
    if ordered.len() as u64 != coverage || root.capsule_len != coverage * CAPSULE as u64 {
        return Err("root cut");
    }
    let raw = fs::read(cold.join("capsules.bin")).map_err(|_| "miss-caps")?;
    if raw.len() as u64 != root.capsule_len || seals(&raw) != root.seals {
        return Err("bad capsule seal");
    }
    let mut expected = BTreeMap::new();
    for (i, chunk) in raw.as_chunks::<CAPSULE>().0.iter().enumerate() {
        let cap = Capsule::decode(chunk)?;
        if cap != ordered[i] || cap.position != i as u64 + 1 {
            return Err("wrong-caps");
        }
        if expected.insert(cap.name, cap.position).is_some() {
            return Err("duplicate name");
        }
    }
    let first = m.page_read_sectors;
    m.verify_read += raw.len() as u64;
    for desc in &root.recent {
        let (page, _) = read_recent(cold, desc, m)?;
        for (slot, name) in page.names.iter().enumerate() {
            if expected.get(name) != Some(&(desc.base + slot as u64 + 1)) {
                return Err("recent mismatch");
            }
        }
    }
    for desc in &root.perm {
        let (page, _) = read_perm(cold, desc, m)?;
        for (name, ordinal) in page.entries {
            if expected.get(&name) != Some(&ordinal) {
                return Err("perm mismatch");
            }
        }
    }
    let old: BTreeMap<Id, u64> = expected.into_iter().collect();
    let mut perm_seen = BTreeSet::new();
    for region in &root.regions {
        for target in region.leaves() {
            verify_target_pages(root, cold, &target, &old, region, m, &mut perm_seen)?;
        }
    }
    let mut resolved = BTreeSet::new();
    for cap in ordered {
        let region = root.route(region_of(&cap.name))?;
        let map = region.map()?;
        let (target, _) = region.trail(&map, &cap.name)?;
        if !target_contains(root, cold, &target, &cap.name, cap.position, m)? {
            return Err("route omission");
        }
        if !resolved.insert(cap.name) {
            return Err("duplicate resolved");
        }
    }
    if resolved.len() != ordered.len() {
        return Err("incomplete coverage");
    }
    m.verify_read += (m.page_read_sectors - first) * SECTOR as u64;
    Ok(())
}
