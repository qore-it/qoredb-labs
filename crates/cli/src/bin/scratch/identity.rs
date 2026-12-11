//! Linux O_PATH identity handles for scratch cleanup.
//!
//! A held `O_PATH|NOFOLLOW|CLOEXEC` descriptor pins the captured directory or
//! authority inode, so a path that is dropped and replaced cannot reuse the
//! same device/inode while cleanup is pending. Evidence files hold a duplicate
//! of the actual created descriptor and compare via descriptor metadata.
//!
//! These are metadata-only handles. They never open a writable data descriptor
//! for a directory or for the authority file.

use std::fs::{self, File};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use rustix::fd::OwnedFd;
use rustix::fs::{FileType, Mode, OFlags, fstat, open, openat};

fn dir_flags() -> OFlags {
    OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::DIRECTORY
}

fn file_flags() -> OFlags {
    OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Directory,
    RegularFile,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Identity {
    pub dev: u64,
    pub ino: u64,
    pub kind: Kind,
}

impl Identity {
    pub fn from_file(file: &File, expect: Kind) -> Result<Self, String> {
        let meta = file
            .metadata()
            .map_err(|error| format!("cannot fstat held descriptor: {error}"))?;
        Self::from_metadata(&meta, expect)
    }

    pub fn from_metadata(meta: &fs::Metadata, expect: Kind) -> Result<Self, String> {
        let kind = if meta.file_type().is_dir() {
            Kind::Directory
        } else if meta.file_type().is_file() {
            Kind::RegularFile
        } else {
            return Err("held descriptor is not a regular file or directory".into());
        };
        if kind != expect {
            return Err("held descriptor has the wrong file type".into());
        }
        Ok(Self {
            dev: meta.dev(),
            ino: meta.ino(),
            kind,
        })
    }

    /// `None` means the path no longer exists; `Some(false)` means it now names
    /// a different object.
    pub fn matches_path(self, path: &Path) -> Result<Option<bool>, String> {
        match fs::symlink_metadata(path) {
            Ok(meta) => {
                let kind = if meta.file_type().is_dir() {
                    Some(Kind::Directory)
                } else if meta.file_type().is_file() {
                    Some(Kind::RegularFile)
                } else {
                    None
                };
                Ok(Some(
                    meta.dev() == self.dev && meta.ino() == self.ino && kind == Some(self.kind),
                ))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("cannot stat {}: {error}", path.display())),
        }
    }
}

pub struct Held {
    fd: OwnedFd,
    pub(super) identity: Identity,
}

impl Held {
    pub fn open_dir(path: &Path) -> Result<Self, String> {
        let fd = open(path, dir_flags(), Mode::empty())
            .map_err(|error| format!("cannot open directory {}: {error}", path.display()))?;
        Self::from_fd(fd, Kind::Directory)
    }

    pub fn open_child_dir(&self, name: &str) -> Result<Self, String> {
        let fd = openat(&self.fd, name, dir_flags(), Mode::empty())
            .map_err(|error| format!("cannot open directory {name}: {error}"))?;
        Self::from_fd(fd, Kind::Directory)
    }

    pub fn open_child_file(&self, name: &str) -> Result<Self, String> {
        let fd = openat(&self.fd, name, file_flags(), Mode::empty())
            .map_err(|error| format!("cannot open file {name}: {error}"))?;
        Self::from_fd(fd, Kind::RegularFile)
    }

    pub fn verify_held(&self) -> Result<(), String> {
        let stat =
            fstat(&self.fd).map_err(|error| format!("cannot fstat held descriptor: {error}"))?;
        let kind = match FileType::from_raw_mode(stat.st_mode) {
            FileType::Directory => Kind::Directory,
            FileType::RegularFile => Kind::RegularFile,
            _ => return Err("held descriptor is not a regular file or directory".into()),
        };
        if stat.st_dev != self.identity.dev
            || stat.st_ino != self.identity.ino
            || kind != self.identity.kind
        {
            return Err("held descriptor identity changed".into());
        }
        Ok(())
    }

    pub fn check_path(&self, path: &Path) -> Result<Option<bool>, String> {
        self.verify_held()?;
        self.identity.matches_path(path)
    }

    fn from_fd(fd: OwnedFd, expect: Kind) -> Result<Self, String> {
        let stat =
            fstat(&fd).map_err(|error| format!("cannot fstat opened descriptor: {error}"))?;
        let kind = match FileType::from_raw_mode(stat.st_mode) {
            FileType::Directory => Kind::Directory,
            FileType::RegularFile => Kind::RegularFile,
            _ => return Err("opened descriptor is not a regular file or directory".into()),
        };
        if kind != expect {
            return Err("opened descriptor has the wrong file type".into());
        }
        let identity = Identity {
            dev: stat.st_dev,
            ino: stat.st_ino,
            kind,
        };
        Ok(Self { fd, identity })
    }
}
