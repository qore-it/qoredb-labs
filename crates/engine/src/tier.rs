//! Content-addressed immutable ranges in an explicitly attached directory.
use crate::error::StorageResult;
use crate::{Error, Result, Store, frame};
use rustix::fs::{AtFlags, CWD, Mode, OFlags, linkat, openat};
use rustix::io::Errno;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::ops::Range;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

mod cache;
mod mirror;
mod pool;
mod source;
pub(crate) use cache::{CacheKey, ProofCache};
pub use cache::{DEFAULT_TIER_CACHE_BYTES, MAX_TIER_CACHE_BYTES, TierCacheStatus};
pub(crate) use mirror::Mirror;
#[cfg(test)]
pub(crate) use mirror::arm as arm_mirror;
pub use mirror::{MirrorOptions, RepairStats};
pub(crate) use pool::Pool;
#[cfg(test)]
pub(crate) use pool::arm as arm_pool;
pub use pool::{
    CodeRepairOptions, PoolMemberWork, PoolRepairOptions, TierCodeStatus, TierPoolStatus,
};
pub(crate) use source::Source;

const MAGIC: &[u8; 4] = b"QXL1";
pub(crate) const LOCATOR_BYTES: usize = 76;
const MAX_BYTES: usize = frame::MAX_STORED_BYTES + 80 + 4 * crate::partition::MAX_ROWS;

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) struct Locator {
    len: usize,
    digest: [u8; 32],
}

impl Locator {
    pub fn len(self) -> usize {
        self.len
    }
    pub fn new(bytes: &[u8]) -> Self {
        Self {
            len: bytes.len(),
            digest: Sha256::digest(bytes).into(),
        }
    }

    pub fn encode(self) -> [u8; LOCATOR_BYTES] {
        let mut buf = [0; LOCATOR_BYTES];
        buf[..4].copy_from_slice(MAGIC);
        buf[4..12].copy_from_slice(&(self.len as u64).to_be_bytes());
        buf[12..44].copy_from_slice(&self.digest);
        let hash = Sha256::digest(&buf[..44]);
        buf[44..].copy_from_slice(&hash);
        buf
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != LOCATOR_BYTES
            || !bytes.starts_with(MAGIC)
            || Sha256::digest(&bytes[..44]).as_slice() != &bytes[44..]
        {
            return Err(Error::Corrupt("invalid tier locator"));
        }
        let len = u64::from_be_bytes(bytes[4..12].try_into().expect("locator length"));
        if !(1..=MAX_BYTES as u64).contains(&len) {
            return Err(Error::Corrupt("tier range length out of bounds"));
        }
        Ok(Self {
            len: len as usize,
            digest: bytes[12..44].try_into().expect("locator digest"),
        })
    }

    fn name(self) -> String {
        let mut name = String::with_capacity(68);
        for b in self.digest {
            write!(name, "{b:02x}").expect("string");
        }
        name.push_str(".qpk");
        name
    }
}

#[derive(Default, Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TierReadMode {
    #[default]
    Whole,
    Frame,
    Auto,
}

impl Store {
    /// Auto learns transient proofs on sparse reads, without changing the catalog.
    pub fn with_tier_reads(self, mode: TierReadMode) -> Result<Self> {
        match mode {
            TierReadMode::Auto => self.with_tier_cache(DEFAULT_TIER_CACHE_BYTES),
            TierReadMode::Frame => self.with_policy(Policy::Frame),
            TierReadMode::Whole => self.with_policy(Policy::Whole),
        }
    }

    /// Select automatic reads with a limit on retained encoded verification records.
    pub fn with_tier_cache(self, budget_bytes: usize) -> Result<Self> {
        if !(1..=MAX_TIER_CACHE_BYTES).contains(&budget_bytes) {
            return Err(Error::Invalid(
                "tier cache budget must be 1..=16777216 bytes",
            ));
        }
        self.with_policy(Policy::Auto(Arc::new(ProofCache::new(budget_bytes))))
    }

    fn with_policy(mut self, policy: Policy) -> Result<Self> {
        let tier = self
            .tier
            .as_mut()
            .ok_or(Error::Invalid("tier reads require a bound directory"))?;
        tier.configure(policy);
        Ok(self)
    }

    pub fn tier_cache(&self) -> Result<TierCacheStatus> {
        let id = self.info()?.store_id;
        let mode = self.tier_read_mode();
        Ok(match self.tier.as_ref().and_then(Tier::cache) {
            Some(cache) => cache.status(id),
            None => TierCacheStatus::empty(id, mode),
        })
    }

    pub fn tier_read_mode(&self) -> TierReadMode {
        self.tier.as_ref().map_or(TierReadMode::Whole, Tier::mode)
    }

    pub(crate) fn reset_tier_cache(&mut self) {
        if let Some(tier) = self.tier.as_mut()
            && let Some(cache) = tier.cache()
        {
            tier.configure(Policy::Auto(Arc::new(ProofCache::new(cache.budget()))));
        }
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct ReadCounts {
    pub whole_reads: u64,
    pub whole_bytes: u64,
    pub frame_reads: u64,
    pub frame_bytes: u64,
}

impl ReadCounts {
    pub fn since(self, base: Self) -> Self {
        Self {
            whole_reads: self.whole_reads - base.whole_reads,
            whole_bytes: self.whole_bytes - base.whole_bytes,
            frame_reads: self.frame_reads - base.frame_reads,
            frame_bytes: self.frame_bytes - base.frame_bytes,
        }
    }
}

#[derive(Clone)]
enum Policy {
    Whole,
    Frame,
    Auto(Arc<ProofCache>),
}

// The directory outlives policy changes. Snapshots keep their own binding and policy.
struct Handle {
    files: Arc<Binding>,
    policy: Policy,
    mirror: Option<Arc<Mirror>>,
    pool: Option<Arc<Pool>>,
}

#[derive(Clone)]
pub(crate) struct Tier(Arc<Handle>);

struct Binding {
    path: PathBuf,
    root: OnceLock<PathBuf>,
    dir: File,
    reads: Mutex<ReadCounts>,
}

#[derive(PartialEq, Clone, Copy)]
struct Identity(u64, u64, i64, i64);

fn identity(file: &File) -> Result<Identity> {
    Ok(stamp(&file.metadata().storage()?))
}

fn stamp(meta: &fs::Metadata) -> Identity {
    Identity(meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
}

pub(crate) struct Staged {
    pub locator: Locator,
    pub created: bool,
    verified: Witness,
}

enum Witness {
    Single(Identity),
    Pool(Vec<(usize, Identity)>),
}

impl Tier {
    fn configure(&mut self, policy: Policy) {
        self.0 = Arc::new(Handle {
            files: self.0.files.clone(),
            mirror: self.0.mirror.clone(),
            pool: self.0.pool.clone(),
            policy,
        });
    }

    pub fn open(path: &Path) -> Result<Self> {
        if !fs::symlink_metadata(path)?.is_dir() {
            return Err(Error::Invalid("tier must be an existing real directory"));
        }
        let dir = openat(
            CWD,
            path,
            OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::RDONLY,
            Mode::empty(),
        )
        .storage()?;
        let tier = Self(Arc::new(Handle {
            files: Arc::new(Binding {
                dir: dir.into(),
                path: fs::canonicalize(path)?,
                root: OnceLock::new(),
                reads: Mutex::default(),
            }),
            policy: Policy::Whole,
            mirror: None,
            pool: None,
        }));
        tier.check_binding()?;
        Ok(tier)
    }

    pub fn check_binding(&self) -> Result<()> {
        if !self.available()? {
            return Err(Error::Storage("tier directory no longer attached".into()));
        }
        Ok(())
    }

    fn available(&self) -> Result<bool> {
        let original = self.0.files.dir.metadata().storage()?;
        let path = match fs::symlink_metadata(&self.0.files.path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            result => result.storage()?,
        };
        if !path.is_dir() || (path.dev(), path.ino()) != (original.dev(), original.ino()) {
            return Err(Error::Storage("tier directory identity changed".into()));
        }
        Ok(true)
    }

    pub fn check_root(&self, root: &Path) -> Result<()> {
        let root = fs::canonicalize(root)?;
        let a = self.0.files.dir.metadata()?;
        let b = root.metadata()?;
        if self.0.files.path.starts_with(&root)
            || root.starts_with(&self.0.files.path)
            || (a.dev(), a.ino()) == (b.dev(), b.ino())
        {
            return Err(Error::Invalid(
                "store and tier must be separate directories",
            ));
        }
        if self.0.files.root.get_or_init(|| root.clone()) != &root {
            return Err(Error::Invalid("tier already attached to a different store"));
        }
        Ok(())
    }

    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    fn regular(&self, name: &str) -> Result<Option<(File, fs::Metadata)>> {
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        let file: File = match openat(&self.0.files.dir, name, flags, Mode::empty()) {
            Err(Errno::NOENT) => return Ok(None),
            result => result.storage()?.into(),
        };
        let meta = file.metadata().storage()?;
        if !meta.is_file() || meta.nlink() != 1 {
            return Err(Error::Corrupt(
                "tier object is not a single regular file of the expected length",
            ));
        }
        Ok(Some((file, meta)))
    }

    fn file(&self, loc: Locator) -> Result<Option<File>> {
        let Some((file, meta)) = self.regular(&loc.name())? else {
            return Ok(None);
        };
        if meta.len() != loc.len as u64 {
            return Err(Error::Corrupt(
                "tier object is not a single regular file of the expected length",
            ));
        }
        Ok(Some(file))
    }

    fn required(&self, loc: Locator) -> Result<File> {
        self.file(loc)?
            .ok_or(Error::Corrupt("referenced tier object is missing"))
    }

    fn verified(&self, loc: Locator, mut file: &File) -> Result<Vec<u8>> {
        let mut bytes = vec![0; loc.len];
        file.read_exact(&mut bytes).storage()?;
        if Locator::new(&bytes) != loc {
            return Err(Error::Corrupt("tier object checksum mismatch"));
        }
        Ok(bytes)
    }

    pub fn read(&self, loc: Locator) -> Result<Vec<u8>> {
        if self.pool().is_some() {
            return self
                .fetch_pool(loc, 0..loc.len, &loc.digest, false)
                .map(|v| v.bytes);
        }
        self.read_file(loc, &self.required(loc)?)
    }

    fn read_file(&self, loc: Locator, file: &File) -> Result<Vec<u8>> {
        let bytes = self.verified(loc, file)?;
        let mut reads = self.0.files.reads.lock().unwrap_or_else(|e| e.into_inner());
        reads.whole_reads = reads.whole_reads.saturating_add(1);
        reads.whole_bytes = reads.whole_bytes.saturating_add(bytes.len() as u64);
        Ok(bytes)
    }

    pub fn existing(&self, locator: Locator) -> Result<(Vec<u8>, Staged)> {
        self.check_binding()?;
        if self.pool().is_some() {
            let fetched = self.fetch_pool(locator, 0..locator.len, &locator.digest, false)?;
            return Ok((
                fetched.bytes,
                Staged {
                    locator,
                    created: false,
                    verified: Witness::Pool(fetched.sources.into_iter().flatten().collect()),
                },
            ));
        }
        let file = self.required(locator)?;
        let verified = identity(&file)?;
        let bytes = self.read_file(locator, &file)?;
        Ok((
            bytes,
            Staged {
                locator,
                created: false,
                verified: Witness::Single(verified),
            },
        ))
    }

    pub fn mode(&self) -> TierReadMode {
        match self.0.policy {
            Policy::Whole => TierReadMode::Whole,
            Policy::Frame => TierReadMode::Frame,
            Policy::Auto(_) => TierReadMode::Auto,
        }
    }

    pub fn cache(&self) -> Option<&ProofCache> {
        match &self.0.policy {
            Policy::Auto(cache) => Some(cache),
            _ => None,
        }
    }

    pub fn read_frame(&self, loc: Locator, span: Range<usize>, expected: &[u8]) -> Result<Vec<u8>> {
        if span.is_empty() || span.end > loc.len || span.len() > frame::MAX_STORED_BYTES {
            return Err(Error::Corrupt("invalid tier frame span"));
        }
        if self.pool().is_some() {
            return self.fetch_pool(loc, span, expected, true).map(|v| v.bytes);
        }
        let file = self.required(loc)?;
        let mut bytes = vec![0; span.len()];
        file.read_exact_at(&mut bytes, span.start as u64)
            .storage()?;
        if Sha256::digest(&bytes).as_slice() != expected {
            return Err(Error::Corrupt("tier frame checksum mismatch"));
        }
        let mut reads = self.0.files.reads.lock().unwrap_or_else(|e| e.into_inner());
        reads.frame_reads = reads.frame_reads.saturating_add(1);
        reads.frame_bytes = reads.frame_bytes.saturating_add(bytes.len() as u64);
        Ok(bytes)
    }

    pub fn reads(&self) -> ReadCounts {
        *self.0.files.reads.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn publish_new(&self, name: &str, bytes: &[u8]) -> Result<bool> {
        let flags = OFlags::TMPFILE | OFlags::RDWR | OFlags::CLOEXEC;
        let mut file: File = openat(&self.0.files.dir, ".", flags, Mode::RUSR | Mode::WUSR)
            .storage()?
            .into();
        file.write_all(bytes).storage()?;
        file.sync_all().storage()?;
        let fd = format!("/proc/self/fd/{}", file.as_raw_fd());
        match linkat(CWD, fd, &self.0.files.dir, name, AtFlags::SYMLINK_FOLLOW) {
            Ok(()) => Ok(true),
            Err(Errno::EXIST) => Ok(false),
            Err(error) => Err(Error::Storage(format!("tier object publication: {error}"))),
        }
    }

    fn sync_directory(&self) -> Result<()> {
        self.0.files.dir.sync_all().storage()?;
        if let Some(parent) = self.0.files.path.parent() {
            File::open(parent).storage()?.sync_all().storage()?;
        }
        Ok(())
    }

    pub fn stage(&self, bytes: &[u8]) -> Result<Staged> {
        self.check_binding()?;
        let loc = Locator::new(bytes);
        if let Some(pool) = self.pool() {
            return pool.stage(loc, bytes);
        }
        let (created, verified) = self.stage_one(loc, bytes)?;
        Ok(Staged {
            locator: loc,
            created,
            verified: Witness::Single(verified),
        })
    }

    fn stage_one(&self, loc: Locator, bytes: &[u8]) -> Result<(bool, Identity)> {
        self.stage_named(&loc.name(), loc, bytes)
    }

    fn stage_named(&self, name: &str, loc: Locator, bytes: &[u8]) -> Result<(bool, Identity)> {
        self.check_binding()?;
        let created = self.regular(name)?.is_none() && self.publish_new(name, bytes)?;
        let file = self.named_file(name, loc.len)?;
        let verified = identity(&file)?;
        if self.verified(loc, &file)? != bytes {
            return Err(Error::Corrupt("tier object differs from source"));
        }
        file.sync_all().storage()?;
        self.sync_directory()?;
        Ok((created, verified))
    }

    fn named_file(&self, name: &str, len: usize) -> Result<File> {
        self.regular(name)?
            .filter(|(_, m)| m.len() == len as u64)
            .map(|(f, _)| f)
            .ok_or(Error::Corrupt("staged tier file missing or changed length"))
    }

    pub fn confirm(&self, staged: &Staged) -> Result<()> {
        self.check_binding()?;
        match (&staged.verified, self.pool()) {
            (Witness::Single(id), None) if identity(&self.required(staged.locator)?)? == *id => {
                Ok(())
            }
            (Witness::Pool(ids), Some(pool)) => pool.confirm(staged.locator, ids),
            _ => Err(Error::Corrupt(
                "staged tier object changed before publication",
            )),
        }
    }
}
