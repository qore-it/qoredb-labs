//! Actual shard pages, capsule log, bounded front lookup and staged flush.
use super::codec::{CAPSULE, Capsule, Id, PAGE, SECTOR, SHARDS, SLOTS, map_name, shard};
use super::install;
use super::root::{Gate, Meter, PageDesc, Result, Root, ShardDesc, digest, page_path};
use crate::map::Map;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};

type Page = super::codec::Page;
type Stamp = (u64, u64, i64, i64, u64);
struct Guard {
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

fn read_page(
    cold: &Path,
    si: usize,
    d: &PageDesc,
    m: &mut Meter,
    g: &mut Vec<Guard>,
) -> Result<Page> {
    let path = page_path(cold, si, d.page);
    let f = File::open(&path).map_err(|_| "miss-page")?;
    if f.metadata().map_err(|_| "miss-page")?.len() != PAGE as u64 {
        return Err("page length");
    }
    let mut raw = [0u8; PAGE];
    f.read_exact_at(&mut raw, 0).map_err(|_| "trunc-page")?;
    m.page_read_sectors += 1;
    if digest(&raw) != d.digest {
        return Err("bad-seal");
    }
    let page = Page::decode(&raw)?;
    if usize::from(page.shard) != si {
        return Err("wrong shard");
    }
    g.push(Guard::capture(&f, &path)?);
    Ok(page)
}

fn cap_offset(ordinal: u64) -> Result<u64> {
    ordinal
        .checked_sub(1)
        .and_then(|n| n.checked_mul(CAPSULE as u64))
        .ok_or("ord-wrap")
}

fn read_capsule(
    cold: &Path,
    root: &Root,
    ordinal: u64,
    m: &mut Meter,
    g: &mut Vec<Guard>,
) -> Result<Capsule> {
    let off = cap_offset(ordinal)?;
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
        if len != 0 {
            f.read_exact_at(&mut bytes[at..at + len], start)
                .map_err(|_| "trunc-caps")?;
        }
        m.capsule_read_sectors += 1;
        if root.seals.get(sector as usize) != Some(&digest(&bytes[at..at + len])) {
            return Err("corrupt-caps");
        }
    }
    if count == 2 {
        m.straddle_reads += 1;
    }
    g.push(Guard::capture(&f, &path)?);
    let inside = (off - first * SECTOR as u64) as usize;
    Capsule::decode(bytes[inside..inside + CAPSULE].try_into().unwrap())
}

fn page_ordinal(
    cold: &Path,
    root: &Root,
    name: &Id,
    m: &mut Meter,
    g: &mut Vec<Guard>,
) -> Result<Option<u64>> {
    let si = shard(name);
    let s = &root.shards[si];
    if s.pages.is_empty() {
        return Ok(None);
    }
    let map = Map::decode(&s.map).map_err(|_| "bad map")?;
    let d = s.pages.get(usize::from(map.get(name))).ok_or("bad label")?;
    Ok(read_page(cold, si, d, m, g)?.find(name))
}

pub fn contains(cold: &Path, root: &Root, name: &Id, m: &mut Meter) -> Result<Option<u64>> {
    if let Some(c) = root.front.iter().find(|c| c.name == *name) {
        return Ok(Some(c.position));
    }
    page_ordinal(cold, root, name, m, &mut Vec::new())
}

pub struct Home {
    root: Root,
    cold: PathBuf,
    expected: [u8; 32],
}
pub struct Pending<'a> {
    origin: &'a Home,
    selected: [u8; 32],
    policy: u64,
    result: Option<Capsule>,
    guards: Vec<Guard>,
}

pub fn open(home: &Path, cold: &Path, gate: &Gate, m: &mut Meter) -> Result<Home> {
    let bytes = fs::read(home.join("current")).map_err(|_| "miss-home")?;
    m.startup_read += bytes.len() as u64;
    gate.check_bytes(&bytes)?;
    let root = Root::decode(&bytes)?;
    if fs::metadata(cold.join("capsules.bin"))
        .map_err(|_| "miss-caps")?
        .len()
        < root.capsule_len
    {
        return Err("trunc-caps");
    }
    Ok(Home {
        root,
        cold: cold.to_path_buf(),
        expected: gate.selected_digest(),
    })
}

impl Home {
    pub fn coverage(&self) -> Result<u64> {
        self.root.coverage()
    }

    pub fn resolve(&self, gate: &Gate, side: bool, id: &str, m: &mut Meter) -> Result<Pending<'_>> {
        if !gate.allowed() || gate.selected_digest() != self.expected {
            return Err("stale-root");
        }
        let name = map_name(id, side)?;
        let mut result = None;
        for c in &self.root.front {
            if c.name == name && result.replace(*c).is_some() {
                return Err("duplicate front");
            }
        }
        let mut guards = Vec::new();
        if result.is_none()
            && let Some(ordinal) = page_ordinal(&self.cold, &self.root, &name, m, &mut guards)?
        {
            let c = read_capsule(&self.cold, &self.root, ordinal, m, &mut guards)?;
            if c.scope != 1 + u8::from(side) || c.name != name || c.position != ordinal {
                return Err("wrong-out");
            }
            result = Some(c);
        }
        Ok(Pending {
            origin: self,
            selected: self.expected,
            policy: gate.policy(),
            result,
            guards,
        })
    }

    pub fn finish(
        &self,
        gate: &Gate,
        p: Pending<'_>,
        intent: Option<&str>,
    ) -> Result<Option<(u64, Capsule)>> {
        if !gate.allowed() || p.policy != gate.policy() || p.selected != gate.selected_digest() {
            return Err("stale");
        }
        if !std::ptr::eq(self, p.origin) {
            return Err("expired");
        }
        if p.guards.iter().any(|g| !g.live()) {
            return Err("lost-bytes");
        }
        if let Some(c) = p.result {
            if intent.is_some_and(|want| c.intent_hex() != want) {
                return Err("intent");
            }
            Ok(Some((c.position, c)))
        } else {
            Ok(None)
        }
    }
}

fn next_page(cold: &Path, si: usize, m: &mut Meter) -> Result<u32> {
    // Fenced single writer. Never reuse an abandoned page number.
    let path = cold.join(format!("s{si}/next"));
    let raw = fs::read(&path).map_err(|_| "counter missing")?;
    m.counter_read += raw.len() as u64;
    let next = u32::from_le_bytes(raw.try_into().map_err(|_| "counter length")?);
    let successor = next.checked_add(1).ok_or("page span")?;
    let f = File::options()
        .write(true)
        .open(path)
        .map_err(|_| "counter open")?;
    f.write_all_at(&successor.to_le_bytes(), 0)
        .and_then(|()| f.sync_all())
        .map_err(|_| "counter update")?;
    m.counter_write += 4;
    Ok(next)
}

fn write_page(cold: &Path, si: usize, page: u32, raw: &[u8; PAGE], m: &mut Meter) -> Result<()> {
    let mut f = File::create_new(page_path(cold, si, page)).map_err(|_| "page exists")?;
    f.write_all(raw).map_err(|_| "page write")?;
    f.sync_all().map_err(|_| "page sync")?;
    File::open(cold.join(format!("s{si}")))
        .and_then(|dir| dir.sync_all())
        .map_err(|_| "directory sync")?;
    m.page_write_sectors += 1;
    m.page_write_calls += 1;
    Ok(())
}

#[derive(Clone)]
pub struct Plan {
    pub before: Root,
    pub after: Root,
    policy: u64,
    pub pages_written: Vec<(usize, u32)>,
}

pub fn stage_flush(cold: &Path, root: &Root, gate: &Gate, m: &mut Meter) -> Result<Option<Plan>> {
    gate.check_root(root)?;
    if root.front.is_empty() {
        return Ok(None);
    }
    let mut after = root.clone();
    after.through = root.coverage()?;
    after.front.clear();
    let mut groups = vec![Vec::new(); SHARDS];
    for c in &root.front {
        groups[shard(&c.name)].push(*c);
    }
    let mut written = Vec::new();
    for (si, group) in groups.into_iter().enumerate() {
        if group.is_empty() {
            continue;
        }
        let mut pages = Vec::new();
        for d in &root.shards[si].pages {
            let page = read_page(cold, si, d, m, &mut Vec::new())?;
            m.rebuild_pages_read += 1;
            pages.push(page.entries);
        }
        let old_len = pages.len();
        let mut add: Vec<(Id, u64)> = group.iter().map(|c| (c.name, c.position)).collect();
        let mut seen = BTreeSet::new();
        if add.iter().any(|(n, _)| !seen.insert(*n))
            || pages.iter().flatten().any(|(n, _)| seen.contains(n))
        {
            return Err("dup-member");
        }
        let mut start = pages.len();
        if let Some(last) = pages.last_mut() {
            let free = SLOTS - last.len();
            if free > 0 && !add.is_empty() {
                let k = free.min(add.len());
                last.extend(add.drain(..k));
                start = pages.len() - 1;
            }
        }
        while !add.is_empty() {
            let k = SLOTS.min(add.len());
            pages.push(add.drain(..k).collect());
        }
        let mut descs = root.shards[si].pages.clone();
        let runs = u8::try_from(pages.len()).map_err(|_| "map runs")?;
        for ci in start..pages.len() {
            let page = Page::new(si, pages[ci].clone())?;
            let raw = page.encode()?;
            let disk = next_page(cold, si, m)?;
            write_page(cold, si, disk, &raw, m)?;
            let d = PageDesc {
                page: disk,
                digest: digest(&raw),
            };
            if ci < old_len {
                if ci != old_len - 1 {
                    return Err("off-path change");
                }
                descs[ci] = d;
            } else {
                if ci != descs.len() {
                    return Err("page order");
                }
                descs.push(d);
            }
            written.push((si, disk));
        }
        let mut items = Vec::new();
        for (pi, entries) in pages.iter().enumerate() {
            for (name, _) in entries {
                items.push((name.to_vec(), pi as u8));
            }
        }
        let built = Map::build(&items, runs).map_err(|_| "map build")?;
        if items.iter().any(|(key, label)| built.get(key) != *label) {
            return Err("map route");
        }
        after.shards[si] = ShardDesc {
            pages: descs,
            map: built.encode(),
        };
        m.map_rebuilds += 1;
        m.shard_rebuilds += 1;
    }
    Ok(Some(Plan {
        before: root.clone(),
        after,
        policy: gate.policy(),
        pages_written: written,
    }))
}

pub fn publish_plan(
    cold: &Path,
    gate: &mut Gate,
    plan: &Plan,
    homes: &[&Path; 2],
    m: &mut Meter,
) -> Result<()> {
    if !gate.allowed() || gate.policy() != plan.policy || gate.check_root(&plan.before).is_err() {
        return Err("old-owner");
    }
    install::validate_flush(&plan.before, &plan.after, cold, m)?;
    gate.publish(&plan.before, &plan.after, homes, m)
}

// Serialized operation: acquisition copies the complete answer and
// closes the files. Any pending release rechecks the selected binding.
fn remove(
    cold: &Path,
    selected: &Root,
    shard: usize,
    desc: &PageDesc,
    m: &mut Meter,
) -> Result<()> {
    if selected.shards[shard]
        .pages
        .iter()
        .any(|p| p.page == desc.page)
    {
        return Err("live page");
    }
    let path = page_path(cold, shard, desc.page);
    let raw = fs::read(&path).map_err(|_| "missing retirement")?;
    m.cleanup_read += raw.len() as u64;
    if digest(&raw) != desc.digest {
        return Err("retirement identity");
    }
    fs::remove_file(&path).map_err(|_| "unlink")?;
    File::open(path.parent().unwrap())
        .and_then(|dir| dir.sync_all())
        .map_err(|_| "retirement sync")
}

pub fn retire(
    cold: &Path,
    gate: &Gate,
    before: &Root,
    selected: &Root,
    m: &mut Meter,
) -> Result<()> {
    gate.check_root(selected)?;
    for (si, (old, new)) in before.shards.iter().zip(&selected.shards).enumerate() {
        if let Some(i) = old.pages.len().checked_sub(1)
            && old.pages[i] != new.pages[i]
        {
            remove(cold, selected, si, &old.pages[i], m)?;
            m.retired_pages += 1;
            m.retired_bytes += PAGE as u64;
        }
    }
    Ok(())
}

pub fn abandon_plan(
    cold: &Path,
    gate: &Gate,
    selected: &Root,
    plan: &Plan,
    m: &mut Meter,
) -> Result<()> {
    gate.check_root(selected)?;
    for &(si, page) in &plan.pages_written {
        let desc = plan.after.shards[si]
            .pages
            .iter()
            .find(|v| v.page == page)
            .ok_or("unknown work")?;
        remove(cold, selected, si, desc, m)?;
        m.abandoned_pages += 1;
        m.abandoned_bytes += PAGE as u64;
    }
    Ok(())
}
