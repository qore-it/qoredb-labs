//! Local durable-style immutable blobs, persistent paths, tape and lookups.
pub use super::lookup::{
    lookup_forward, lookup_ordinal, read_page, read_region, read_tape, write_tape,
};
use super::root::{Link, Meter, PATH_SLOTS, PathNode, Result, digest};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BlobKind {
    Path,
    Leaf,
    Page,
    Tape,
}

pub struct Store {
    pub cold: PathBuf,
    next: u32,
    pub(super) writing: Option<Vec<u32>>,
}

impl Store {
    pub fn create(cold: &Path) -> Result<Self> {
        fs::create_dir_all(cold.join("blobs")).map_err(|_| "cold create")?;
        let mut store = Self {
            cold: cold.to_path_buf(),
            next: 1,
            writing: None,
        };
        store.save_next(&mut Meter::default())?;
        Ok(store)
    }

    pub fn open(cold: &Path) -> Result<Self> {
        let raw = fs::read(cold.join("next")).map_err(|_| "miss-next")?;
        let next = u32::from_le_bytes(raw.try_into().map_err(|_| "bad next")?);
        if next == 0 {
            return Err("bad next");
        }
        Ok(Self {
            cold: cold.to_path_buf(),
            next,
            writing: None,
        })
    }

    fn save_next(&mut self, m: &mut Meter) -> Result<()> {
        let temp = self.cold.join("next.tmp");
        let dest = self.cold.join("next");
        let mut f = File::create(&temp).map_err(|_| "next temp")?;
        f.write_all(&self.next.to_le_bytes())
            .map_err(|_| "next write")?;
        f.sync_all().map_err(|_| "next sync")?;
        fs::rename(&temp, &dest).map_err(|_| "next rename")?;
        File::open(&self.cold)
            .and_then(|f| f.sync_all())
            .map_err(|_| "next directory")?;
        m.metadata_write_bytes += 4;
        Ok(())
    }

    fn alloc(&mut self, m: &mut Meter) -> Result<u32> {
        let id = self.next;
        self.next = self.next.checked_add(1).ok_or("file overflow")?;
        self.save_next(m)?;
        Ok(id)
    }

    pub fn blob_path(&self, file: u32) -> PathBuf {
        self.cold.join("blobs").join(format!("f{file:08}.bin"))
    }

    pub fn write_blob(&mut self, kind: BlobKind, bytes: &[u8], m: &mut Meter) -> Result<Link> {
        if bytes.is_empty() || bytes.len() > 8192 {
            return Err("blob width");
        }
        let file = self.alloc(m)?;
        let path = self.blob_path(file);
        let mut f = File::create_new(&path).map_err(|_| "blob exists")?;
        let written = f
            .write_all(bytes)
            .and_then(|_| f.sync_all())
            .and_then(|_| File::open(self.cold.join("blobs"))?.sync_all())
            .and_then(|_| fs::read(&path));
        if !written.is_ok_and(|read| read == bytes) {
            fs::remove_file(&path).map_err(|_| "partial cleanup")?;
            return Err("blob readback");
        }
        if let Some(attempt) = &mut self.writing {
            attempt.push(file);
        }
        m.blob_writes += 1;
        m.blob_write_bytes += bytes.len() as u64;
        m.peak_blob_bytes = m
            .peak_blob_bytes
            .max(m.blob_write_bytes - m.retired_bytes - m.abandoned_bytes);
        m.blob_readback_bytes += bytes.len() as u64;
        match kind {
            BlobKind::Path => {
                m.path_writes += 1;
                m.path_write_bytes += bytes.len() as u64;
            }
            BlobKind::Leaf => {
                m.leaf_writes += 1;
                m.leaf_write_bytes += bytes.len() as u64;
            }
            BlobKind::Page => {
                m.page_writes += 1;
                m.page_write_bytes += bytes.len() as u64;
            }
            BlobKind::Tape => {
                m.tape_writes += 1;
                m.tape_write_bytes += bytes.len() as u64;
            }
        }
        Ok(Link {
            file,
            digest: digest(bytes),
            bytes: bytes.len() as u32,
        })
    }
}

fn stamp(m: &fs::Metadata) -> (u64, u64, i64, i64, u64) {
    (m.dev(), m.ino(), m.ctime(), m.ctime_nsec(), m.len())
}

#[derive(Clone, Debug)]
pub struct Guard {
    pub file: u32,
    pub path: PathBuf,
    stamp: (u64, u64, i64, i64, u64),
}

impl Guard {
    fn capture(file: u32, path: &Path, f: &File) -> Result<Self> {
        let meta = f.metadata().map_err(|_| "miss-selected")?;
        Ok(Self {
            file,
            path: path.to_path_buf(),
            stamp: stamp(&meta),
        })
    }

    pub fn live(&self) -> bool {
        fs::symlink_metadata(&self.path).is_ok_and(|meta| stamp(&meta) == self.stamp)
    }
}

pub fn blob_path(cold: &Path, file: u32) -> PathBuf {
    cold.join("blobs").join(format!("f{file:08}.bin"))
}

pub fn read_blob(
    cold: &Path,
    link: Link,
    kind: BlobKind,
    m: &mut Meter,
    guards: Option<&mut Vec<Guard>>,
) -> Result<Vec<u8>> {
    let path = blob_path(cold, link.file);
    let f = File::open(&path).map_err(|_| "miss-blob")?;
    if f.metadata().map_err(|_| "miss-blob")?.len() != u64::from(link.bytes) {
        return Err("blob length");
    }
    let mut bytes = vec![0u8; link.bytes as usize];
    f.read_exact_at(&mut bytes, 0).map_err(|_| "blob trunc")?;
    m.blob_reads += 1;
    m.blob_read_bytes += bytes.len() as u64;
    match kind {
        BlobKind::Path => {
            m.path_reads += 1;
            m.path_bytes += bytes.len() as u64;
        }
        BlobKind::Leaf => {
            m.leaf_reads += 1;
            m.leaf_bytes += bytes.len() as u64;
        }
        BlobKind::Page => {
            m.page_reads += 1;
            m.page_bytes += bytes.len() as u64;
        }
        BlobKind::Tape => {
            m.tape_reads += 1;
            m.tape_bytes += bytes.len() as u64;
        }
    }
    if digest(&bytes) != link.digest {
        return Err("bad-seal");
    }
    if let Some(list) = guards {
        list.push(Guard::capture(link.file, &path, &f)?);
    }
    Ok(bytes)
}

fn index_at(index: u32, level: u8) -> u32 {
    let width = 4u32.pow(u32::from(level - 1));
    (index / width) % PATH_SLOTS as u32
}

pub fn path_get(
    cold: &Path,
    root: Link,
    height: u8,
    index: u32,
    m: &mut Meter,
    mut guards: Option<&mut Vec<Guard>>,
) -> Result<Option<Link>> {
    if index >= 4u32.pow(u32::from(height)) {
        return Err("path index");
    }
    let mut link = root;
    for level in (1..=height).rev() {
        let bytes = read_blob(cold, link, BlobKind::Path, m, guards.as_deref_mut())?;
        let node = PathNode::decode(bytes.as_slice().try_into().map_err(|_| "path width")?)?;
        if node.level != level {
            return Err("path level");
        }
        let slot = node.slots[index_at(index, level) as usize];
        if level == 1 {
            return Ok(slot);
        }
        let Some(next) = slot else {
            return Ok(None);
        };
        link = next;
    }
    Err("path height")
}

pub fn path_update(
    store: &mut Store,
    old_root: Link,
    height: u8,
    index: u32,
    new_leaf: Link,
    m: &mut Meter,
) -> Result<(Link, Vec<u32>, Vec<u32>)> {
    if index >= 4u32.pow(u32::from(height)) {
        return Err("path index");
    }
    let mut old_nodes: Vec<Option<PathNode>> = vec![None; height as usize + 1];
    let mut old_links: Vec<Option<Link>> = vec![None; height as usize + 1];
    let mut current = Some(old_root);
    for level in (1..=height).rev() {
        let Some(link) = current else { break };
        let bytes = read_blob(&store.cold, link, BlobKind::Path, m, None)?;
        let node = PathNode::decode(bytes.as_slice().try_into().map_err(|_| "path width")?)?;
        if node.level != level {
            return Err("path level");
        }
        old_links[level as usize] = Some(link);
        current = if level > 1 {
            node.slots[index_at(index, level) as usize]
        } else {
            None
        };
        old_nodes[level as usize] = Some(node);
    }
    let mut child = new_leaf;
    let mut superseded = Vec::new();
    let mut created = Vec::new();
    for level in 1..=height {
        let mut slots = old_nodes[level as usize]
            .as_ref()
            .map_or([None; PATH_SLOTS], |n| n.slots);
        slots[index_at(index, level) as usize] = Some(child);
        let node = PathNode { level, slots };
        let bytes = node.encode()?;
        let link = store.write_blob(BlobKind::Path, &bytes, m)?;
        created.push(link.file);
        if let Some(old) = old_links[level as usize] {
            superseded.push(old.file);
        }
        child = link;
    }
    Ok((child, superseded, created))
}

struct Retired {
    bytes: u64,
}

pub struct LeaseState {
    counts: BTreeMap<u32, u32>,
    retired: BTreeMap<u32, Retired>,
    cold: PathBuf,
    readers: usize,
}

impl LeaseState {
    pub fn create(cold: &Path) -> Self {
        Self {
            counts: BTreeMap::new(),
            retired: BTreeMap::new(),
            cold: cold.to_path_buf(),
            readers: 0,
        }
    }

    pub fn acquire(&mut self, guards: &[Guard]) -> Result<()> {
        if self.readers >= 8 {
            return Err("reader budget");
        }
        self.readers += 1;
        let mut seen = std::collections::BTreeSet::new();
        for g in guards {
            if seen.insert(g.file) {
                *self.counts.entry(g.file).or_default() += 1;
            }
        }
        Ok(())
    }

    pub fn release(&mut self, guards: &[Guard], m: &mut Meter) {
        self.readers -= 1;
        let mut seen = std::collections::BTreeSet::new();
        for g in guards {
            if !seen.insert(g.file) {
                continue;
            }
            let Some(count) = self.counts.get_mut(&g.file) else {
                continue;
            };
            *count -= 1;
            if *count != 0 {
                continue;
            }
            self.counts.remove(&g.file);
        }
        self.sweep(m);
    }

    fn sweep(&mut self, m: &mut Meter) {
        self.retired.retain(|file, info| {
            if self.counts.contains_key(file)
                || fs::remove_file(blob_path(&self.cold, *file)).is_err()
            {
                return true;
            }
            m.retired_files += 1;
            m.retired_bytes += info.bytes;
            false
        });
    }

    pub fn ready(&mut self, m: &mut Meter) -> Result<()> {
        self.sweep(m);
        if self.retired.keys().any(|id| !self.counts.contains_key(id)) {
            return Err("cleanup debt");
        }
        Ok(())
    }

    pub fn retire(&mut self, files: &[u32], m: &mut Meter) -> Result<()> {
        let mut seen = std::collections::BTreeSet::new();
        for &file in files {
            if !seen.insert(file) || file == 0 || self.retired.contains_key(&file) {
                continue;
            }
            let path = blob_path(&self.cold, file);
            let meta = fs::symlink_metadata(&path).map_err(|_| "missing retired blob")?;
            let info = Retired { bytes: meta.len() };
            self.retired.insert(file, info);
        }
        self.sweep(m);
        Ok(())
    }

    pub fn deferred_len(&self) -> usize {
        self.retired.len()
    }
}
