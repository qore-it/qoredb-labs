use super::*;
use rustix::fs::OFlags;
use std::{
    fs::{self, Metadata, OpenOptions},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::PathBuf,
};

#[derive(PartialEq, Eq)]
pub(in crate::quorum::indexed) struct Stamp {
    dev: u64,
    inode: u64,
    len: u64,
    changed: (i64, i64),
    modified: (i64, i64),
}

impl Stamp {
    pub(in crate::quorum::indexed) fn of(m: std::io::Result<Metadata>) -> Result<Self> {
        let m = m.map_err(|_| Failure::Unavailable)?;
        require(m.is_file() && m.nlink() == 1)?;
        Ok(Self {
            dev: m.dev(),
            inode: m.ino(),
            len: m.len(),
            changed: (m.ctime(), m.ctime_nsec()),
            modified: (m.mtime(), m.mtime_nsec()),
        })
    }
    pub(in crate::quorum::indexed) fn matches(&self, file: &File, path: &Path) -> Result<()> {
        require(
            *self == Self::of(file.metadata())? && *self == Self::of(fs::symlink_metadata(path))?,
        )
    }
}

pub(in crate::quorum::indexed) fn checked(
    path: &Path,
    expected: usize,
) -> Result<(File, Stamp, Vec<u8>)> {
    let stamp = Stamp::of(fs::symlink_metadata(path))?;
    require(stamp.len == expected as u64)?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(path)
        .map_err(|_| Failure::Unavailable)?;
    stamp.matches(&file, path)?;
    let bytes = reader::read(&file, 0, expected)?;
    stamp.matches(&file, path)?;
    Ok((file, stamp, bytes))
}

/// A live handle, never a serializable promise. The files are exclusively managed.
pub struct Owner {
    pub(super) role: usize,
    pub(super) file: File,
    path: PathBuf,
    stamp: Stamp,
    selection: Selection,
}

impl Owner {
    pub(super) fn check(&self) -> Result<()> {
        self.stamp.matches(&self.file, &self.path)
    }
    pub fn verified_bytes(&self) -> u64 {
        self.stamp.len
    }
}

impl Directory {
    pub fn attest(&self, dir: &Path, role: usize) -> Result<Owner> {
        let expected = self.holders.get(role).ok_or(Failure::Invalid)?;
        let path = std::path::absolute(dir.join(format!("{role}.pack")))
            .map_err(|_| Failure::Unavailable)?;
        let (file, stamp, bytes) = checked(&path, self.stripes.len() * PAGE)?;
        require(sum(&bytes) == *expected)?;
        stamp.matches(&file, &path)?;
        Ok(Owner {
            file,
            path,
            role,
            stamp,
            selection: self.selection.clone(),
        })
    }
}

impl Selection {
    pub fn directory(&self, dir: &Path, role: usize) -> Result<Directory> {
        if role >= 3 {
            return Err(Failure::Invalid);
        }
        let (_, _, raw) = checked(&dir.join(format!("{role}.root")), PAGE)?;
        self.parse(&raw)
    }

    /// Only live holders of this exact generation count toward the threshold.
    pub fn mount<'a>(&self, dir: &Path, owners: &[&'a Owner]) -> Result<Mount<'a>> {
        if owners.len() < self.k || owners.len() > self.k + 2 {
            return Err(Failure::Unavailable);
        }
        let mut roles = BTreeSet::new();
        let mut files = BTreeSet::new();
        for o in owners {
            if o.selection != *self
                || !roles.insert(o.role)
                || !files.insert((o.stamp.dev, o.stamp.inode))
            {
                return Err(Failure::Stale);
            }
            o.check()?;
        }
        let mut holders = owners.to_vec();
        holders.sort_unstable_by_key(|o| o.role);
        let book = self.directory(dir, holders[0].role)?;
        let mounted = Mount {
            book,
            holders,
            work: Work::default(),
        };
        mounted.check(self.anchor.tip.slot)?;
        Ok(mounted)
    }
}
