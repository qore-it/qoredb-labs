//! Actual temporary files: directory leaves, capsule log, root and reopen.
use super::codec::{CAPSULE, Capsule, Id, LEAF, Leaf, MAX_ENTRIES, SECTOR};
use super::install::{append_checked, check_replacement};
use super::root::{Gate, LeafDesc, Meter, Result, Root, capsule_offset, digest};
use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};

pub(super) const DIRECTORY: &str = "directory.bin";
pub(super) const CAPSULES: &str = "capsules.bin";

type Stamp = (u64, u64, i64, i64, u64);
struct Guard {
    path: PathBuf,
    stamp: Stamp,
}
fn stamp(meta: &fs::Metadata) -> Stamp {
    (
        meta.dev(),
        meta.ino(),
        meta.ctime(),
        meta.ctime_nsec(),
        meta.len(),
    )
}
impl Guard {
    fn capture(file: &File, path: &Path) -> Result<Self> {
        let meta = file.metadata().map_err(|_| "miss-sel")?;
        Ok(Self {
            path: path.to_path_buf(),
            stamp: stamp(&meta),
        })
    }
    fn live(&self) -> bool {
        fs::symlink_metadata(&self.path).is_ok_and(|meta| stamp(&meta) == self.stamp)
    }
}

fn read_leaf(
    cold: &Path,
    desc: &LeafDesc,
    meter: &mut Meter,
    guards: &mut Vec<Guard>,
) -> Result<Leaf> {
    let path = cold.join(DIRECTORY);
    let file = File::open(&path).map_err(|_| "miss-leaf")?;
    let meta = file.metadata().map_err(|_| "miss-leaf")?;
    let offset = desc.page.checked_mul(SECTOR as u64).ok_or("leaf-wrap")?;
    let end = offset.checked_add(SECTOR as u64).ok_or("leaf-wrap")?;
    if meta.len() < end {
        return Err("trunc-leaf");
    }
    let mut page = [0u8; LEAF];
    file.read_exact_at(&mut page, offset)
        .map_err(|_| "trunc-leaf")?;
    meter.leaf_read_sectors += 1;
    if digest(&page) != desc.digest {
        return Err("corrupt-leaf");
    }
    let leaf = Leaf::decode(&page)?;
    if leaf.scope != desc.scope || leaf.entries.first().map(|entry| entry.0) != Some(desc.low) {
        return Err("bad-route");
    }
    guards.push(Guard::capture(&file, &path)?);
    Ok(leaf)
}

fn read_capsule(
    cold: &Path,
    root: &Root,
    ordinal: u64,
    meter: &mut Meter,
    guards: &mut Vec<Guard>,
) -> Result<Capsule> {
    let offset = capsule_offset(ordinal)?;
    let end = offset.checked_add(CAPSULE as u64).ok_or("ord-wrap")?;
    ensure!(end <= root.capsule_len, "wrong-out");
    let first = offset / SECTOR as u64;
    let last = (end - 1) / SECTOR as u64;
    let count = usize::try_from(last - first + 1).map_err(|_| "capsule span")?;
    ensure!(count <= 2, "capsule span");
    let path = cold.join(CAPSULES);
    let file = File::open(&path).map_err(|_| "miss-caps")?;
    let meta = file.metadata().map_err(|_| "miss-caps")?;
    ensure!(meta.len() >= end, "trunc-caps");
    let mut bytes = [0u8; 2 * SECTOR];
    for i in 0..count {
        let start = (first + i as u64) * SECTOR as u64;
        let available = usize::try_from(root.capsule_len.saturating_sub(start).min(SECTOR as u64))
            .map_err(|_| "capsule span")?;
        let at = i * SECTOR;
        if available != 0 {
            file.read_exact_at(&mut bytes[at..at + available], start)
                .map_err(|_| "trunc-caps")?;
        }
        meter.capsule_read_sectors += 1;
        let sector = usize::try_from(first).map_err(|_| "ord-wrap")? + i;
        ensure!(
            root.seals.get(sector) == Some(&digest(&bytes[at..at + available])),
            "corrupt-caps"
        );
    }
    if count == 2 {
        meter.straddle_reads += 1;
    }
    guards.push(Guard::capture(&file, &path)?);
    let inside = usize::try_from(offset - first * SECTOR as u64).map_err(|_| "capsule span")?;
    let raw: [u8; CAPSULE] = bytes[inside..inside + CAPSULE].try_into().unwrap();
    Capsule::decode(&raw)
}

pub(super) fn read_verify_page(
    file: &File,
    length: u64,
    page: u64,
    meter: &mut Meter,
) -> Result<[u8; LEAF]> {
    let offset = page.checked_mul(SECTOR as u64).ok_or("leaf-wrap")?;
    let end = offset.checked_add(SECTOR as u64).ok_or("leaf-wrap")?;
    ensure!(length >= end, "trunc-leaf");
    let mut out = [0u8; LEAF];
    file.read_exact_at(&mut out, offset)
        .map_err(|_| "trunc-leaf")?;
    meter.verify_read += SECTOR as u64;
    Ok(out)
}

fn write_page(cold: &Path, page: u64, raw: &[u8; LEAF]) -> Result<()> {
    let file = OpenOptions::new()
        .write(true)
        .open(cold.join(DIRECTORY))
        .map_err(|_| "miss-leaf")?;
    let offset = page.checked_mul(SECTOR as u64).ok_or("leaf-wrap")?;
    file.write_all_at(raw, offset).map_err(|_| "leaf write")?;
    file.sync_all().map_err(|_| "leaf sync")?;
    Ok(())
}
fn write_leaf_page(cold: &Path, page: u64, raw: &[u8; LEAF], meter: &mut Meter) -> Result<()> {
    write_page(cold, page, raw)?;
    meter.leaf_write += LEAF as u64;
    meter.leaf_write_pages += 1;
    meter.leaf_write_calls += 1;
    Ok(())
}
fn next_leaf_page(cold: &Path) -> Result<u64> {
    let meta = fs::metadata(cold.join(DIRECTORY)).map_err(|_| "miss-leaf")?;
    ensure!(meta.len() % LEAF as u64 == 0, "leaf alignment");
    Ok(meta.len() / LEAF as u64)
}
fn append_leaf(cold: &Path, leaf: Leaf, meter: &mut Meter) -> Result<LeafDesc> {
    let raw = leaf.encode()?;
    let page = next_leaf_page(cold)?;
    write_leaf_page(cold, page, &raw, meter)?;
    Ok(LeafDesc {
        scope: leaf.scope,
        low: leaf.entries[0].0,
        page,
        digest: digest(&raw),
    })
}
fn leaf_slot(root: &Root, scope: u8, name: Id) -> Result<usize> {
    root.leaves
        .partition_point(|d| (d.scope, d.low) <= (scope, name))
        .checked_sub(1)
        .filter(|&i| root.leaves[i].scope == scope)
        .ok_or("no leaf route")
}

fn route_insert(
    cold: &Path,
    root: &Root,
    at: usize,
    capsule: &Capsule,
    meter: &mut Meter,
) -> Result<Vec<LeafDesc>> {
    let (name, position) = (capsule.name, capsule.position);
    let old = root.leaves[at].clone();
    let mut guards = Vec::new();
    let leaf = read_leaf(cold, &old, meter, &mut guards)?;
    ensure!(leaf.find(&name).is_none(), "dup-member");
    let replacement = if leaf.entries.len() == MAX_ENTRIES {
        let (left, right) = leaf.split_overflow(name, position)?;
        vec![
            append_leaf(cold, left, meter)?,
            append_leaf(cold, right, meter)?,
        ]
    } else {
        let mut next = leaf;
        next.insert(name, position)?;
        vec![append_leaf(cold, next, meter)?]
    };
    Ok(root.replace_leaf(at, replacement)?.leaves)
}

pub fn archive_tail(
    cold: &Path,
    root: &Root,
    expected: &Capsule,
    gate: &Gate,
    meter: &mut Meter,
) -> Result<Root> {
    gate.check_root(root)?;
    ensure!(
        root.tail.first().ok_or("missing tail")? == expected,
        "wrong tail"
    );
    ensure!(
        root.through.checked_add(1) == Some(expected.position),
        "tail position"
    );
    let at = leaf_slot(root, expected.scope, expected.name).or_else(|_| {
        // First new key below a populated scope's current minimum.
        let first = root.leaves.partition_point(|d| d.scope < expected.scope);
        root.leaves
            .get(first)
            .filter(|d| d.scope == expected.scope)
            .map(|_| first)
            .ok_or("new scope")
    })?;
    let leaves = route_insert(cold, root, at, expected, meter)?;
    let mut next = root.clone();
    next.leaves = leaves;
    check_replacement(cold, root, &next, at, Some(expected), meter)?;
    append_checked(cold, root, &mut next, expected, meter)?;
    next.through = expected.position;
    next.tail = root.tail[1..].to_vec();
    meter.retired_pages += 1;
    meter.retired_bytes += LEAF as u64;
    Ok(next)
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub before: Root,
    pub after: Root,
    pub policy: u64,
    pub pages: Vec<u64>,
    pub retired: Vec<u64>,
}

pub fn stage_split(
    cold: &Path,
    root: &Root,
    scope: u8,
    id: Id,
    gate: &Gate,
    meter: &mut Meter,
) -> Result<Plan> {
    gate.check_root(root).map_err(|_| "old-owner")?;
    let at = leaf_slot(root, scope, id)?;
    let old = root.leaves[at].clone();
    let mut guards = Vec::new();
    let leaf = read_leaf(cold, &old, meter, &mut guards)?;
    ensure!(leaf.entries.len() >= 2, "leaf too small to split");
    let mid = leaf.entries.len() / 2;
    let left = Leaf::new(scope, leaf.entries[..mid].to_vec())?;
    let right = Leaf::new(scope, leaf.entries[mid..].to_vec())?;
    let (first, second) = (
        append_leaf(cold, left, meter)?,
        append_leaf(cold, right, meter)?,
    );
    let pages = vec![first.page, second.page];
    let after = root.replace_leaf(at, vec![first, second])?;
    Ok(Plan {
        before: root.clone(),
        after,
        policy: gate.policy(),
        pages,
        retired: vec![old.page],
    })
}

pub fn select_plan(
    cold: &Path,
    gate: &Gate,
    current: &Root,
    plan: &Plan,
    meter: &mut Meter,
) -> Result<Root> {
    if !gate.allowed() || gate.policy() != plan.policy || current != &plan.before {
        return Err("old-owner");
    }
    gate.check_root(current).map_err(|_| "old-owner")?;
    let [old] = plan.retired.as_slice() else {
        return Err("retire set");
    };
    let at = current
        .leaves
        .iter()
        .position(|d| d.page == *old)
        .ok_or("missing predecessor")?;
    check_replacement(cold, current, &plan.after, at, None, meter)?;
    meter.retired_pages += plan.retired.len() as u64;
    meter.retired_bytes += plan.retired.len() as u64 * LEAF as u64;
    Ok(plan.after.clone())
}
pub fn abandon_plan(plan: &Plan, meter: &mut Meter) {
    meter.abandoned_pages += plan.pages.len() as u64;
    meter.abandoned_bytes += plan.pages.len() as u64 * LEAF as u64;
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

pub fn open(home: &Path, cold: &Path, gate: &Gate, meter: &mut Meter) -> Result<Home> {
    let bytes = fs::read(home.join("current")).map_err(|_| "miss-home")?;
    meter.startup_read += bytes.len() as u64;
    gate.check_bytes(&bytes)?;
    let root = Root::decode(&bytes)?;
    let cap_meta = fs::metadata(cold.join(CAPSULES)).map_err(|_| "miss-caps")?;
    if cap_meta.len() < root.capsule_len {
        return Err("trunc-caps");
    }
    // An unpublished append may already be on disk. Only the sealed
    // prefix participates in lookup and validation on this root.
    let dir_meta = fs::metadata(cold.join(DIRECTORY)).map_err(|_| "miss-leaf")?;
    let max_page = root.leaves.iter().map(|desc| desc.page).max().unwrap_or(0);
    let needed = max_page
        .checked_add(1)
        .and_then(|n| n.checked_mul(SECTOR as u64))
        .ok_or("leaf-wrap")?;
    if dir_meta.len() < needed {
        return Err("trunc-leaf");
    }
    Ok(Home {
        root,
        cold: cold.to_path_buf(),
        expected: gate.selected_digest(),
    })
}

impl Home {
    pub fn root(&self) -> &Root {
        &self.root
    }
    pub fn coverage(&self) -> Result<u64> {
        self.root.coverage()
    }
    pub fn resolve(
        &self,
        gate: &Gate,
        side: bool,
        id: &str,
        meter: &mut Meter,
    ) -> Result<Pending<'_>> {
        gate.current(&self.expected)?;
        let (scope, name) = (if side { 2 } else { 1 }, super::codec::map_name(id)?);
        let mut result = None;
        for capsule in &self.root.tail {
            if capsule.scope == scope && capsule.name == name && result.replace(*capsule).is_some()
            {
                return Err("duplicate tail");
            }
        }
        let mut guards = Vec::new();
        if result.is_none()
            && let Ok(at) = leaf_slot(&self.root, scope, name)
        {
            let desc = &self.root.leaves[at];
            let leaf = read_leaf(&self.cold, desc, meter, &mut guards)?;
            if let Some(ordinal) = leaf.find(&name) {
                let capsule = read_capsule(&self.cold, &self.root, ordinal, meter, &mut guards)?;
                if capsule.scope != scope || capsule.name != name || capsule.position != ordinal {
                    return Err("wrong-out");
                }
                result = Some(capsule);
            }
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
        pending: Pending<'_>,
        expected_intent: Option<&str>,
    ) -> Result<Option<(u64, Capsule)>> {
        if !gate.allowed()
            || pending.policy != gate.policy()
            || pending.selected != gate.selected_digest()
        {
            return Err("stale");
        }
        if !std::ptr::eq(self, pending.origin) {
            return Err("expired");
        }
        if pending.guards.iter().any(|guard| !guard.live()) {
            return Err("lost-bytes");
        }
        if let Some(capsule) = pending.result {
            if let Some(expected) = expected_intent
                && capsule.intent_hex() != expected
            {
                return Err("intent");
            }
            Ok(Some((capsule.position, capsule)))
        } else {
            Ok(None)
        }
    }
}

pub fn write_fault_capsule(cold: &Path, ordinal: u64, byte: u8, meter: &mut Meter) -> Result<()> {
    let offset = capsule_offset(ordinal)?;
    let file = OpenOptions::new()
        .write(true)
        .open(cold.join(CAPSULES))
        .map_err(|_| "miss-caps")?;
    file.write_all_at(&[byte], offset + 20)
        .map_err(|_| "fault write")?;
    file.sync_all().map_err(|_| "fault sync")?;
    meter.fault_write += 1;
    Ok(())
}
pub fn write_fault_page(cold: &Path, page: u64, raw: &[u8; LEAF], meter: &mut Meter) -> Result<()> {
    write_page(cold, page, raw)?;
    meter.fault_write += LEAF as u64;
    Ok(())
}
