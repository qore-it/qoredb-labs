//! Immutable local blobs, allocator, readback and metered reads/writes.
use super::format::{self, Link, Result, need};
use serde::Serialize;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Page,
    Tape,
    Correction,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Meter {
    pub blob_writes: u64,
    pub blob_write_bytes: u64,
    pub blob_reads: u64,
    pub blob_read_bytes: u64,
    pub blob_readback_bytes: u64,
    pub tape_reads: u64,
    pub tape_bytes: u64,
    pub tape_writes: u64,
    pub tape_write_bytes: u64,
    pub page_reads: u64,
    pub page_bytes: u64,
    pub page_writes: u64,
    pub page_write_bytes: u64,
    pub correction_reads: u64,
    pub correction_bytes: u64,
    pub correction_writes: u64,
    pub correction_write_bytes: u64,
    pub relocations: u64,
    pub first_moves: u64,
    pub repeated_moves: u64,
    pub back_moves: u64,
    pub metadata_write_bytes: u64,
    pub metadata_readback_bytes: u64,
    pub home_write: u64,
    pub home_readback: u64,
    pub home_dir_sync: u64,
    pub startup_read: u64,
    pub validation_read_bytes: u64,
    pub validation_page_reads: u64,
    pub validation_tape_reads: u64,
    pub validation_correction_reads: u64,
    pub peak_stage_bytes: u64,
    pub abandoned_files: u64,
    pub abandoned_bytes: u64,
    pub abandoned_home_bytes: u64,
    pub retired_files: u64,
    pub retired_bytes: u64,
}

pub fn blob_path(cold: &Path, file: u32) -> PathBuf {
    cold.join("blobs").join(format!("f{file:08}.bin"))
}

pub fn read_blob_at(
    cold: &Path,
    link: Link,
    kind: Kind,
    m: &mut Meter,
    withheld: Option<&BTreeSet<u32>>,
) -> Result<Vec<u8>> {
    if withheld.is_some_and(|set| set.contains(&link.file)) {
        return Err("withheld");
    }
    let bytes = fs::read(blob_path(cold, link.file)).map_err(|_| "miss-blob")?;
    m.blob_reads += 1;
    m.blob_read_bytes += bytes.len() as u64;
    match kind {
        Kind::Page => {
            m.page_reads += 1;
            m.page_bytes += bytes.len() as u64;
        }
        Kind::Tape => {
            m.tape_reads += 1;
            m.tape_bytes += bytes.len() as u64;
        }
        Kind::Correction => {
            m.correction_reads += 1;
            m.correction_bytes += bytes.len() as u64;
        }
    }
    need(bytes.len() == link.bytes as usize, "blob length")?;
    need(format::digest(&bytes) == link.digest, "blob digest")?;
    Ok(bytes)
}

pub struct Store {
    pub cold: PathBuf,
    next: u32,
}

impl Store {
    pub fn create(cold: &Path, m: &mut Meter) -> Result<Self> {
        fs::create_dir_all(cold.join("blobs")).map_err(|_| "cold create")?;
        let mut store = Self {
            cold: cold.to_path_buf(),
            next: 1,
        };
        need(!cold.join("alloc").exists(), "allocator exists")?;
        store.save_next(m)?;
        Ok(store)
    }

    pub fn open(cold: &Path, highest: u32, m: &mut Meter) -> Result<Self> {
        let raw = fs::read(cold.join("alloc")).map_err(|_| "miss-alloc")?;
        m.startup_read += raw.len() as u64;
        let next = u32::from_le_bytes(raw.try_into().map_err(|_| "bad alloc")?);
        need(next > highest, "bad alloc")?;
        Ok(Self {
            cold: cold.to_path_buf(),
            next,
        })
    }

    fn save_next(&mut self, m: &mut Meter) -> Result<()> {
        let temp = self.cold.join("alloc.new");
        let dest = self.cold.join("alloc");
        let mut f = File::create(&temp).map_err(|_| "alloc temp")?;
        f.write_all(&self.next.to_le_bytes())
            .map_err(|_| "alloc write")?;
        f.sync_all().map_err(|_| "alloc sync")?;
        let read = fs::read(&temp).map_err(|_| "alloc readback")?;
        need(read == self.next.to_le_bytes(), "alloc readback")?;
        fs::rename(&temp, &dest).map_err(|_| "alloc rename")?;
        File::open(&self.cold)
            .and_then(|d| d.sync_all())
            .map_err(|_| "alloc dir")?;
        m.metadata_write_bytes += 4;
        m.metadata_readback_bytes += 4;
        Ok(())
    }

    pub fn alloc(&mut self, m: &mut Meter) -> Result<u32> {
        let id = self.next;
        self.next = self.next.checked_add(1).ok_or("file overflow")?;
        self.save_next(m)?;
        Ok(id)
    }

    pub fn blob_path(&self, file: u32) -> PathBuf {
        blob_path(&self.cold, file)
    }

    pub fn write_blob(&mut self, kind: Kind, bytes: &[u8], m: &mut Meter) -> Result<Link> {
        need(!bytes.is_empty() && bytes.len() <= 8192, "blob width")?;
        let file = self.alloc(m)?;
        let path = self.blob_path(file);
        let mut f = File::create_new(&path).map_err(|_| "blob allocation")?;
        let write = (|| -> std::io::Result<()> {
            f.write_all(bytes)?;
            f.sync_all()?;
            File::open(self.cold.join("blobs"))?.sync_all()?;
            Ok(())
        })();
        if write.is_err() {
            let _ = fs::remove_file(&path);
            return Err("blob write");
        }
        let read = fs::read(&path).map_err(|_| "blob readback")?;
        if read != bytes {
            let _ = fs::remove_file(&path);
            return Err("blob readback");
        }
        m.blob_writes += 1;
        m.blob_write_bytes += bytes.len() as u64;
        m.blob_readback_bytes += read.len() as u64;
        match kind {
            Kind::Page => {
                m.page_writes += 1;
                m.page_write_bytes += bytes.len() as u64;
            }
            Kind::Tape => {
                m.tape_writes += 1;
                m.tape_write_bytes += bytes.len() as u64;
            }
            Kind::Correction => {
                m.correction_writes += 1;
                m.correction_write_bytes += bytes.len() as u64;
            }
        }
        Ok(Link {
            file,
            digest: format::digest(bytes),
            bytes: bytes.len() as u32,
        })
    }

    pub fn delete_blob(&self, file: u32, bytes: u32, m: &mut Meter, retired: bool) -> Result<()> {
        let path = self.blob_path(file);
        let len = fs::metadata(&path).map_err(|_| "missing delete")?.len();
        need(len == u64::from(bytes), "delete width")?;
        fs::remove_file(&path).map_err(|_| "delete failed")?;
        File::open(self.cold.join("blobs"))
            .and_then(|d| d.sync_all())
            .map_err(|_| "delete sync")?;
        if retired {
            m.retired_files += 1;
            m.retired_bytes += len;
        } else {
            m.abandoned_files += 1;
            m.abandoned_bytes += len;
        }
        Ok(())
    }
}
