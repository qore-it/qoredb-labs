//! Immutable objects. The names are derived from checked numbers, never paths
//! recovered from a transaction, manifest or client.
use super::{BankWrite, Error, Layout, MAX_PACK, Result, StoreId, Work};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub(super) const MAX_INDEX: usize = 2 << 20;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub(super) enum Lane {
    Index,
    Hot,
    Replica,
    Online,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Blob {
    pub lane: Lane,
    pub revision: u64,
    pub id: u64,
    pub bytes: u64,
    pub digest: String,
}

impl Blob {
    pub fn validate(&self) -> Result<()> {
        let cap = if self.lane == Lane::Index {
            MAX_INDEX
        } else {
            MAX_PACK
        };
        if self.revision == 0
            || self.bytes == 0
            || self.bytes > cap as u64
            || self.digest.len() != 64
            || !self.digest.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(Error::Corrupt("invalid object descriptor"));
        }
        Ok(())
    }

    pub fn path(&self, layout: &Layout) -> PathBuf {
        layout
            .lane(self.lane)
            .join(format!("{:016x}-{:08x}.bin", self.revision, self.id))
    }
}

impl Layout {
    pub(super) fn lane(&self, lane: Lane) -> PathBuf {
        match lane {
            Lane::Index => self.home.join("index"),
            Lane::Hot => self.home.join("hot"),
            Lane::Replica => self.replica.clone(),
            Lane::Online => self.online.clone(),
        }
    }
}

pub(super) fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(64);
    for b in Sha256::digest(bytes) {
        write!(&mut out, "{b:02x}").expect("formatting a string");
    }
    out
}

pub(super) fn read_file(path: &Path, max: usize) -> Result<Vec<u8>> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > max as u64 {
        return Err(Error::Corrupt("not a bounded regular file"));
    }
    let mut raw = Vec::with_capacity(meta.len() as usize);
    File::open(path)?
        .take(max as u64 + 1)
        .read_to_end(&mut raw)?;
    if raw.len() as u64 != meta.len() {
        return Err(Error::Corrupt("file size changed"));
    }
    Ok(raw)
}

pub(super) fn create_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = File::create_new(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}

pub(super) fn sync(dir: &Path) -> Result<()> {
    File::open(dir)?.sync_all()?;
    Ok(())
}

pub(super) fn remove(path: &Path) -> Result<bool> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn fresh_dir(dir: &Path) -> Result<()> {
    fs::create_dir(dir)?;
    let absolute = dir.canonicalize()?;
    sync(
        absolute
            .parent()
            .ok_or(Error::Invalid("store needs a parent"))?,
    )
}

fn checked_dir(dir: &Path) -> Result<PathBuf> {
    if !dir.symlink_metadata()?.is_dir() {
        return Err(Error::Invalid("expected a private directory"));
    }
    Ok(dir.canonicalize()?)
}

fn marker(id: StoreId, lane: Lane) -> Vec<u8> {
    format!("keel-v1:{id}:{lane:?}").into_bytes()
}

fn exclusive(f: &File) -> Result<()> {
    match f.try_lock() {
        Ok(()) => Ok(()),
        Err(std::fs::TryLockError::WouldBlock) => Err(Error::Busy),
        Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
    }
}

pub(super) struct Disk {
    pub layout: Layout,
    pub work: Work,
    pub strategy: BankWrite,
    #[cfg(test)]
    pub capture: Option<super::tree::tuck::Capture>,
    #[cfg(test)]
    pub clasp: super::clasp::Mode,
    #[cfg(test)]
    pub skein: super::skein::Policy,
    _lock: File,
}

pub(super) const LANES: [Lane; 4] = [Lane::Index, Lane::Hot, Lane::Replica, Lane::Online];

impl Disk {
    // Count actual removed file lengths, including sparse extent spans.
    // A failed attempt may have created only a prefix.
    pub fn discard(&mut self, path: &Path) -> Result<()> {
        let size = match path.symlink_metadata() {
            Ok(m) => m.len(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        if remove(path)? {
            self.work.retired_bytes += size;
            self.work.retired_files += 1;
        }
        Ok(())
    }
    pub fn sync_home(&mut self) -> Result<()> {
        sync(&self.layout.home)?;
        self.work.directory_syncs += 1;
        Ok(())
    }
    pub fn sync_lane(&mut self, lane: Lane) -> Result<()> {
        sync(&self.layout.lane(lane))?;
        self.work.directory_syncs += 1;
        self.work.index_dir_syncs += u64::from(lane == Lane::Index);
        Ok(())
    }
    pub fn create(layout: Layout) -> Result<(Self, StoreId)> {
        let mut random = [0; 16];
        File::open("/dev/urandom")?.read_exact(&mut random)?;
        let domain = StoreId(random);
        fresh_dir(&layout.home)?;
        let mut lock = File::create_new(layout.home.join("OWNER"))?;
        exclusive(&lock)?;
        lock.write_all(&random)?;
        lock.sync_all()?;
        for lane in LANES {
            let dir = layout.lane(lane);
            fresh_dir(&dir)?;
            create_file(&dir.join("ROLE"), &marker(domain, lane))?;
            sync(&dir)?;
        }
        sync(&layout.home)?;
        Self::mounted(layout, lock, domain)
    }

    pub fn open(layout: Layout) -> Result<(Self, StoreId)> {
        let home = checked_dir(&layout.home)?;
        let path = home.join("OWNER");
        if !path.symlink_metadata()?.is_file() {
            return Err(Error::Corrupt("owner type"));
        }
        let lock = OpenOptions::new().read(true).write(true).open(&path)?;
        exclusive(&lock)?;
        let owner = read_file(&path, 16)?;
        let domain = StoreId(owner.try_into().map_err(|_| Error::Corrupt("domain ID"))?);
        Self::mounted(layout, lock, domain)
    }

    fn mounted(layout: Layout, lock: File, domain: StoreId) -> Result<(Self, StoreId)> {
        let layout = Layout {
            home: checked_dir(&layout.home)?,
            replica: checked_dir(&layout.replica)?,
            online: checked_dir(&layout.online)?,
        };
        for lane in LANES {
            let dir = checked_dir(&layout.lane(lane))?;
            if read_file(&dir.join("ROLE"), 128)? != marker(domain, lane) {
                return Err(Error::Corrupt("foreign or swapped storage role"));
            }
        }
        Ok((
            Self {
                layout,
                work: Work::default(),
                strategy: BankWrite::Whole,
                #[cfg(test)]
                capture: None,
                #[cfg(test)]
                clasp: Default::default(),
                #[cfg(test)]
                skein: Default::default(),
                _lock: lock,
            },
            domain,
        ))
    }

    pub fn read(&mut self, pin: &Blob) -> Result<Vec<u8>> {
        pin.validate()?;
        let index = pin.lane == Lane::Index;
        if index {
            self.work.index_reads += 1;
        } else {
            self.work.pack_reads += 1;
        }
        let bytes = read_file(&pin.path(&self.layout), pin.bytes as usize)?;
        if index {
            self.work.selected(bytes.len() as u64);
        } else {
            self.work.pack_read_bytes += bytes.len() as u64;
        }
        if bytes.len() as u64 != pin.bytes || digest(&bytes) != pin.digest {
            return Err(Error::Corrupt("object length or digest"));
        }
        #[cfg(test)]
        if !index && let Some(capture) = &mut self.capture {
            capture.packs.push(pin.clone());
        }
        Ok(bytes)
    }

    pub fn write(&mut self, pin: &Blob, bytes: &[u8]) -> Result<()> {
        pin.validate()?;
        let path = pin.path(&self.layout);
        create_file(&path, bytes)?;
        if pin.lane == Lane::Index {
            self.work.index_writes += 1;
            self.work.index_frame_bytes += pin.bytes;
            self.work.span(0, pin.bytes);
            self.work.index_created += 1;
            self.work.index_syncs += 1;
        } else {
            self.work.pack_writes += 1;
            self.work.pack_write_bytes += pin.bytes;
            self.work.pack_syncs += 1;
        }
        let checked = read_file(&path, pin.bytes as usize)?;
        if checked != bytes || digest(&checked) != pin.digest {
            return Err(Error::Corrupt("failed object readback"));
        }
        if pin.lane == Lane::Index {
            self.work.verified(pin.bytes);
        } else {
            self.work.readback_bytes += pin.bytes;
        }
        Ok(())
    }
}

// All index objects begin on 4 KiB boundaries. Round every submitted
// range separately, not the sum, and include a straddled first sector.
fn rounded(start: u64, len: u64, unit: u64) -> u64 {
    if len == 0 {
        0
    } else {
        (start % unit + len).div_ceil(unit) * unit
    }
}

impl Work {
    pub(super) fn selected(&mut self, len: u64) {
        self.index_read_bytes += len;
        self.index_read_512 += rounded(0, len, 512);
        self.index_read_4096 += rounded(0, len, 4096);
    }
    pub(super) fn verified(&mut self, len: u64) {
        self.readback_bytes += len;
        self.index_readback_bytes += len;
        self.index_readback_512 += rounded(0, len, 512);
        self.index_readback_4096 += rounded(0, len, 4096);
    }
    pub(super) fn probe(&mut self, len: u64) {
        self.index_probe_reads += 1;
        self.index_probe_bytes += len;
        self.index_probe_512 += rounded(0, len, 512);
        self.index_probe_4096 += rounded(0, len, 4096);
    }
    pub(super) fn span(&mut self, start: u64, len: u64) {
        self.index_ranges += 1;
        self.index_write_bytes += len;
        self.index_write_512 += rounded(start, len, 512);
        self.index_write_4096 += rounded(start, len, 4096);
    }
}
