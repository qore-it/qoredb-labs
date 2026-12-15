//! Content-addressed immutable ranges in an explicitly attached directory.
use crate::error::StorageResult;
use crate::{Error, Result, frame};
use rustix::fs::{AtFlags, CWD, Mode, OFlags, linkat, openat};
use rustix::io::Errno;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAGIC: &[u8; 4] = b"QXL1";
pub(crate) const LOCATOR_BYTES: usize = 76;
const MAX_BYTES: usize = frame::MAX_STORED_BYTES + 80 + 4 * crate::partition::MAX_ROWS;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct Locator {
    len: usize,
    digest: [u8; 32],
}

impl Locator {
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

#[derive(Clone)]
pub(crate) struct Tier(Arc<Binding>);

struct Binding {
    path: PathBuf,
    dir: File,
    reads: Mutex<(u64, u64)>,
}

#[derive(PartialEq)]
struct Identity(u64, u64, i64, i64);

fn identity(file: &File) -> Result<Identity> {
    let meta = file.metadata().storage()?;
    Ok(Identity(
        meta.dev(),
        meta.ino(),
        meta.ctime(),
        meta.ctime_nsec(),
    ))
}

pub(crate) struct Staged {
    pub locator: Locator,
    pub created: bool,
    verified: Identity,
}

impl Tier {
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
        let tier = Self(Arc::new(Binding {
            dir: dir.into(),
            path: fs::canonicalize(path)?,
            reads: Mutex::default(),
        }));
        tier.check_binding()?;
        Ok(tier)
    }

    pub fn check_binding(&self) -> Result<()> {
        let original = self.0.dir.metadata().storage()?;
        let path = fs::symlink_metadata(&self.0.path).storage()?;
        if !path.is_dir() || (path.dev(), path.ino()) != (original.dev(), original.ino()) {
            return Err(Error::Storage("tier directory identity changed".into()));
        }
        Ok(())
    }

    pub fn check_root(&self, root: &Path) -> Result<()> {
        let root = fs::canonicalize(root)?;
        if self.0.path.starts_with(&root) || root.starts_with(&self.0.path) {
            return Err(Error::Invalid(
                "store and tier must be separate directories",
            ));
        }
        Ok(())
    }

    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    fn file(&self, loc: Locator) -> Result<Option<File>> {
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        let file: File = match openat(&self.0.dir, loc.name(), flags, Mode::empty()) {
            Err(Errno::NOENT) => return Ok(None),
            result => result.storage()?.into(),
        };
        let meta = file.metadata().storage()?;
        if !meta.is_file() || meta.nlink() != 1 || meta.len() != loc.len as u64 {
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
        let bytes = self.verified(loc, &self.required(loc)?)?;
        let mut reads = self.0.reads.lock().unwrap_or_else(|e| e.into_inner());
        reads.0 = reads.0.saturating_add(1);
        reads.1 = reads.1.saturating_add(bytes.len() as u64);
        Ok(bytes)
    }

    pub fn reads(&self) -> (u64, u64) {
        *self.0.reads.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn stage(&self, bytes: &[u8]) -> Result<Staged> {
        self.check_binding()?;
        let loc = Locator::new(bytes);
        let mut created = false;
        if self.file(loc)?.is_none() {
            let flags = OFlags::TMPFILE | OFlags::RDWR | OFlags::CLOEXEC;
            let mut file: File = openat(&self.0.dir, ".", flags, Mode::RUSR | Mode::WUSR)
                .storage()?
                .into();
            file.write_all(bytes).storage()?;
            file.sync_all().storage()?;
            let fd = format!("/proc/self/fd/{}", file.as_raw_fd());
            match linkat(CWD, fd, &self.0.dir, loc.name(), AtFlags::SYMLINK_FOLLOW) {
                Ok(()) => created = true,
                Err(Errno::EXIST) => {}
                Err(error) => {
                    return Err(Error::Storage(format!("tier object publication: {error}")));
                }
            }
        }
        let file = self.required(loc)?;
        let verified = identity(&file)?;
        if self.verified(loc, &file)? != bytes {
            return Err(Error::Corrupt("tier object differs from source"));
        }
        file.sync_all().storage()?;
        self.0.dir.sync_all().storage()?;
        if let Some(parent) = self.0.path.parent() {
            File::open(parent).storage()?.sync_all().storage()?;
        }
        Ok(Staged {
            locator: loc,
            created,
            verified,
        })
    }

    pub fn confirm(&self, staged: &Staged) -> Result<()> {
        self.check_binding()?;
        if identity(&self.required(staged.locator)?)? != staged.verified {
            return Err(Error::Corrupt(
                "staged tier object changed before publication",
            ));
        }
        Ok(())
    }
}
