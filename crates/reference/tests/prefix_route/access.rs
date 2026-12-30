//! Sealed page access, capsule reads, lookup and reader guards.
use super::codec::{CAPSULE, Capsule, Id, Result, SECTOR};
use super::map::Map;
use super::root::{Gate, Meter, PageDesc, RecentDesc, Root, digest, page_path};
use super::route::{Target, region_of};
use std::fs::{self, File};
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};

type Stamp = (u64, u64, i64, i64, u64);
#[derive(Clone)]
pub(super) struct Guard {
    path: PathBuf,
    stamp: Stamp,
}
fn stamp(m: &fs::Metadata) -> Stamp {
    (m.dev(), m.ino(), m.ctime(), m.ctime_nsec(), m.len())
}
impl Guard {
    fn capture(f: &File, path: &Path) -> Result<Self> {
        let stamp = stamp(&f.metadata().map_err(|_| "miss-sel")?);
        Ok(Self {
            path: path.to_path_buf(),
            stamp,
        })
    }
    fn live(&self) -> bool {
        fs::symlink_metadata(&self.path).is_ok_and(|m| stamp(&m) == self.stamp)
    }
}

fn open_page(
    cold: &Path,
    page: u32,
    expected: [u8; 32],
    m: &mut Meter,
) -> Result<([u8; 512], Guard)> {
    let path = page_path(cold, page);
    let f = File::open(&path).map_err(|_| "miss-page")?;
    if f.metadata().map_err(|_| "miss-page")?.len() != SECTOR as u64 {
        return Err("page length");
    }
    let mut raw = [0u8; SECTOR];
    f.read_exact_at(&mut raw, 0).map_err(|_| "trunc-page")?;
    m.page_read_sectors += 1;
    if digest(&raw) != expected {
        return Err("bad-seal");
    }
    Ok((raw, Guard::capture(&f, &path)?))
}

pub(super) fn read_recent(
    cold: &Path,
    desc: &RecentDesc,
    m: &mut Meter,
) -> Result<(super::codec::RecentPage, Guard)> {
    let (raw, guard) = open_page(cold, desc.page, desc.digest, m)?;
    Ok((super::codec::RecentPage::decode(&raw)?, guard))
}

pub(super) fn read_perm(
    cold: &Path,
    desc: &PageDesc,
    m: &mut Meter,
) -> Result<(super::codec::PermPage, Guard)> {
    let (raw, guard) = open_page(cold, desc.page, desc.digest, m)?;
    Ok((super::codec::PermPage::decode(&raw)?, guard))
}

pub(super) fn read_capsule(
    cold: &Path,
    root: &Root,
    ordinal: u64,
    m: &mut Meter,
) -> Result<(Capsule, Guard)> {
    let off = (ordinal - 1)
        .checked_mul(CAPSULE as u64)
        .ok_or("ord-wrap")?;
    let end = off.checked_add(CAPSULE as u64).ok_or("ord-wrap")?;
    if end > root.capsule_len {
        return Err("wrong-out");
    }
    let (first, last) = (off / SECTOR as u64, (end - 1) / SECTOR as u64);
    let count = usize::try_from(last - first + 1).map_err(|_| "capsule span")?;
    if count > 2 {
        return Err("capsule span");
    }
    let path = cold.join("capsules.bin");
    let f = File::open(&path).map_err(|_| "miss-caps")?;
    let mut bytes = [0u8; 2 * SECTOR];
    for i in 0..count {
        let sector = first + i as u64;
        let start = sector * SECTOR as u64;
        let len = root.capsule_len.saturating_sub(start).min(SECTOR as u64) as usize;
        let at = i * SECTOR;
        let slice = &mut bytes[at..at + len];
        if len != 0 {
            f.read_exact_at(slice, start).map_err(|_| "trunc-caps")?;
        }
        m.capsule_read_sectors += 1;
        if root.seals.get(sector as usize) != Some(&digest(slice)) {
            return Err("corrupt-caps");
        }
    }
    let inside = (off - first * SECTOR as u64) as usize;
    let raw: [u8; CAPSULE] = bytes[inside..inside + CAPSULE].try_into().unwrap();
    Ok((Capsule::decode(&raw)?, Guard::capture(&f, &path)?))
}

type Resolved = (Option<(u64, Capsule)>, Vec<Guard>);

fn resolve_inner(root: &Root, cold: &Path, name: &Id, m: &mut Meter) -> Result<Resolved> {
    if let Some(&cap) = root.front.iter().find(|c| c.name == *name) {
        let (stored, guard) = read_capsule(cold, root, cap.position, m)?;
        if stored != cap {
            return Err("wrong-out");
        }
        return Ok((Some((cap.position, cap)), vec![guard]));
    }
    if root.empty & (1 << region_of(name)) != 0 {
        return Ok((None, Vec::new()));
    }
    let route = root.route(region_of(name))?;
    let map = route.map()?;
    let (target, path) = route.trail(&map, name)?;
    m.route_bit_queries += path.len() as u64;
    let mut guards = Vec::new();
    let found = match target {
        Target::Recent { page } => {
            let desc = root.recent_page(page)?;
            let (page, guard) = read_recent(cold, desc, m)?;
            guards.push(guard);
            page.find(name).map(|slot| desc.base + slot as u64 + 1)
        }
        Target::Perm { pages, pilot } => {
            let local = if pages.len() == 1 {
                0
            } else {
                let map = Map::decode(&pilot).map_err(|_| "bad pilot")?;
                if map.runs() as usize != pages.len() {
                    return Err("pilot runs");
                }
                usize::from(map.get(name))
            };
            let page = *pages.get(local).ok_or("pilot label")?;
            let desc = root.perm.get(page as usize).ok_or("missing-target")?;
            let (page, guard) = read_perm(cold, desc, m)?;
            guards.push(guard);
            page.find(name)
        }
    };
    let Some(ordinal) = found else {
        return Ok((None, guards));
    };
    let (capsule, guard) = read_capsule(cold, root, ordinal, m)?;
    guards.push(guard);
    if capsule.name != *name || capsule.position != ordinal {
        return Err("wrong-out");
    }
    Ok((Some((ordinal, capsule)), guards))
}

pub(super) fn lookup(
    root: &Root,
    cold: &Path,
    name: &Id,
    m: &mut Meter,
) -> Result<Option<(u64, Capsule)>> {
    resolve_inner(root, cold, name, m).map(|v| v.0)
}

pub struct Home {
    root: Root,
    selected: [u8; 32],
}
pub struct Pending<'a> {
    origin: &'a Home,
    selected: [u8; 32],
    policy: u64,
    result: Option<(u64, Capsule)>,
    guards: Vec<Guard>,
}

impl Home {
    pub fn open(home: &Path, gate: &Gate, m: &mut Meter) -> Result<Self> {
        let bytes = fs::read(gate.path(home, true)).map_err(|_| "miss-home")?;
        m.startup_read += bytes.len() as u64;
        gate.check_bytes(&bytes)?;
        Ok(Self {
            root: Root::decode(&bytes)?,
            selected: digest(&bytes),
        })
    }
    fn check(&self, gate: &Gate) -> Result<()> {
        if !gate.allowed() {
            return Err("denied");
        }
        if gate.selected_digest() != self.selected {
            return Err("stale-root");
        }
        Ok(())
    }
    pub fn resolve(
        &self,
        gate: &Gate,
        cold: &Path,
        name: &Id,
        m: &mut Meter,
    ) -> Result<Pending<'_>> {
        self.check(gate)?;
        let (result, guards) = resolve_inner(&self.root, cold, name, m)?;
        Ok(Pending {
            origin: self,
            selected: self.selected,
            policy: gate.policy(),
            result,
            guards,
        })
    }
    pub fn finish(
        &self,
        gate: &Gate,
        pending: Pending<'_>,
        intent: Option<&str>,
    ) -> Result<Option<(u64, Capsule)>> {
        self.check(gate)?;
        if !std::ptr::eq(self, pending.origin)
            || pending.selected != self.selected
            || pending.policy != gate.policy()
        {
            return Err("stale");
        }
        if pending.guards.iter().any(|g| !g.live()) {
            return Err("lost-bytes");
        }
        if let Some((ordinal, capsule)) = pending.result {
            if intent.is_some_and(|want| capsule.intent_hex() != want) {
                return Err("intent");
            }
            Ok(Some((ordinal, capsule)))
        } else {
            Ok(None)
        }
    }
}

pub struct LeafMembers {
    pub target: Target,
    pub members: Vec<(Id, u64)>,
}

pub(super) fn collect_region_leaves(
    root: &Root,
    cold: &Path,
    region: u8,
    m: &mut Meter,
) -> Result<Vec<LeafMembers>> {
    if root.empty & (1 << region) != 0 {
        return Ok(Vec::new());
    }
    let route = root.route(region)?;
    let route_map = route.map()?;
    let mut out = Vec::new();
    let before = m.page_read_sectors;
    for target in route.leaves() {
        let mut members = Vec::new();
        match &target {
            Target::Recent { page } => {
                let desc = root.recent_page(*page)?;
                let (page, _) = read_recent(cold, desc, m)?;
                for (slot, name) in page.names.iter().enumerate() {
                    if region_of(name) == region && route.trail(&route_map, name)?.0 == target {
                        members.push((*name, desc.base + slot as u64 + 1));
                    }
                }
            }
            Target::Perm { pages, pilot } => {
                let pilot = if pages.len() > 1 {
                    let map = Map::decode(pilot).map_err(|_| "bad pilot")?;
                    if map.runs() as usize != pages.len() {
                        return Err("pilot runs");
                    }
                    Some(map)
                } else {
                    None
                };
                for (local, page) in pages.iter().enumerate() {
                    let desc = root.perm.get(*page as usize).ok_or("missing-target")?;
                    let (page, _) = read_perm(cold, desc, m)?;
                    for (name, ordinal) in page.entries {
                        if region_of(&name) != region {
                            return Err("foreign target");
                        }
                        if pilot
                            .as_ref()
                            .is_some_and(|map| map.get(&name) != local as u8)
                        {
                            return Err("pilot misroute");
                        }
                        if route.trail(&route_map, &name)?.0 != target {
                            return Err("route misroute");
                        }
                        members.push((name, ordinal));
                    }
                }
            }
        }
        if members.is_empty() {
            return Err("empty target");
        }
        out.push(LeafMembers { target, members });
    }
    m.rebuild_input_bytes += (m.page_read_sectors - before) * SECTOR as u64;
    Ok(out)
}
