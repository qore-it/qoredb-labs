use crate::quorum::{Failure, Result};
use rustix::fs::OFlags;
use rustix::io::Errno;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[cfg(test)]
mod tests;

#[cfg(test)]
thread_local! {
    static CLONE_ERROR: std::cell::Cell<Option<Errno>> = const { std::cell::Cell::new(None) };
}

#[derive(Clone, Copy, Debug)]
struct Identity {
    dev: u64,
    ino: u64,
}

impl Identity {
    fn of(metadata: &Metadata) -> Self {
        Self {
            dev: metadata.dev(),
            ino: metadata.ino(),
        }
    }

    fn same(self, metadata: &Metadata) -> bool {
        self.dev == metadata.dev() && self.ino == metadata.ino()
    }
}

#[derive(Debug)]
pub(in crate::quorum::replica) struct Catalog {
    dir: PathBuf,
    file: PathBuf,
    dir_handle: File,
    file_handle: File,
    dir_id: Identity,
    file_id: Identity,
    bytes: u64,
    modified: SystemTime,
}

#[derive(Debug)]
pub(in crate::quorum::replica) struct Fork {
    pub dir: PathBuf,
    pub id: String,
    pub binding: Catalog,
    pub bytes: u64,
    pub cloned: bool,
}

fn identity(metadata: &Metadata) -> Identity {
    Identity::of(metadata)
}

fn io_failure(error: std::io::Error) -> Failure {
    crate::Error::from(error).into()
}

fn pin_error(error: std::io::Error) -> Failure {
    if error.kind() == std::io::ErrorKind::NotFound {
        Failure::Invalid
    } else {
        io_failure(error)
    }
}

fn open_dir(path: &Path) -> Result<(File, Identity)> {
    let before = fs::symlink_metadata(path).map_err(pin_error)?;
    if !before.file_type().is_dir() {
        return Err(Failure::Invalid);
    }
    let flags = (OFlags::NOFOLLOW | OFlags::DIRECTORY).bits() as i32;
    let handle = OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(path)
        .map_err(pin_error)?;
    let opened = handle.metadata().map_err(pin_error)?;
    let after = fs::symlink_metadata(path).map_err(pin_error)?;
    let id = identity(&opened);
    if !opened.file_type().is_dir()
        || !after.file_type().is_dir()
        || !id.same(&before)
        || !id.same(&after)
    {
        return Err(Failure::Invalid);
    }
    Ok((handle, id))
}

fn open_store(path: &Path) -> Result<(File, Identity, u64)> {
    let before = fs::symlink_metadata(path).map_err(pin_error)?;
    if !before.file_type().is_file() || before.nlink() != 1 {
        return Err(Failure::Invalid);
    }
    let handle = OpenOptions::new()
        .read(true)
        .custom_flags(OFlags::NOFOLLOW.bits() as i32)
        .open(path)
        .map_err(pin_error)?;
    let opened = handle.metadata().map_err(pin_error)?;
    let after = fs::symlink_metadata(path).map_err(pin_error)?;
    let id = identity(&opened);
    if !opened.file_type().is_file()
        || opened.nlink() != 1
        || !after.file_type().is_file()
        || after.nlink() != 1
        || !id.same(&before)
        || !id.same(&after)
        || before.len() != opened.len()
        || after.len() != opened.len()
    {
        return Err(Failure::Invalid);
    }
    Ok((handle, id, opened.len()))
}

impl Catalog {
    pub(in crate::quorum::replica) fn pin(dir: &Path) -> Result<Self> {
        let (dir_handle, dir_id) = open_dir(dir)?;
        let file = dir.join(crate::STORE_FILE);
        let (file_handle, file_id, bytes) = open_store(&file)?;
        let modified = file_handle
            .metadata()
            .and_then(|m| m.modified())
            .map_err(pin_error)?;
        let catalog = Self {
            dir: dir.to_path_buf(),
            file,
            dir_handle,
            file_handle,
            dir_id,
            file_id,
            bytes,
            modified,
        };
        catalog.check()?;
        Ok(catalog)
    }

    pub(in crate::quorum::replica) fn check(&self) -> Result<()> {
        if self.current()? != (self.bytes, self.modified) {
            return Err(Failure::Corrupt);
        }
        Ok(())
    }

    pub(in crate::quorum::replica) fn after_write(&mut self) -> Result<()> {
        (self.bytes, self.modified) = self.current()?;
        Ok(())
    }

    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }

    fn current(&self) -> Result<(u64, SystemTime)> {
        let dir = self.dir_handle.metadata().map_err(|_| Failure::Corrupt)?;
        let dir_path = fs::symlink_metadata(&self.dir).map_err(|_| Failure::Corrupt)?;
        if !dir.file_type().is_dir()
            || !dir_path.file_type().is_dir()
            || !self.dir_id.same(&dir)
            || !self.dir_id.same(&dir_path)
        {
            return Err(Failure::Corrupt);
        }
        let file = self.file_handle.metadata().map_err(|_| Failure::Corrupt)?;
        let file_path = fs::symlink_metadata(&self.file).map_err(|_| Failure::Corrupt)?;
        if !file.file_type().is_file()
            || file.nlink() != 1
            || !self.file_id.same(&file)
            || !file_path.file_type().is_file()
            || file_path.nlink() != 1
            || !self.file_id.same(&file_path)
            || file_path.len() != file.len()
        {
            return Err(Failure::Corrupt);
        }
        Ok((file.len(), file.modified().map_err(|_| Failure::Corrupt)?))
    }

    pub(in crate::quorum::replica) fn fork(&self, root: &Path) -> Result<Fork> {
        self.check()?;
        let root_meta = fs::symlink_metadata(root).map_err(pin_error)?;
        if !root_meta.file_type().is_dir() {
            return Err(Failure::Invalid);
        }
        for _ in 0..8 {
            let id = random_id()?;
            let dir = root.join(format!("view-{id}"));
            match fs::DirBuilder::new().mode(0o700).create(&dir) {
                Ok(()) => match self.materialize(root, &dir, id) {
                    Ok(fork) => return Ok(fork),
                    Err(error) => {
                        let _ = fs::remove_file(dir.join(crate::STORE_FILE));
                        let _ = fs::remove_dir(&dir);
                        return Err(error);
                    }
                },
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(io_failure(error)),
            }
        }
        Err(Failure::Unavailable)
    }

    fn materialize(&self, root: &Path, dir: &Path, id: String) -> Result<Fork> {
        let (dir_handle, dir_id) = open_dir(dir)?;
        let file = dir.join(crate::STORE_FILE);
        let mut dest = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(OFlags::NOFOLLOW.bits() as i32)
            .open(&file)
            .map_err(io_failure)?;
        let source_len = self.file_handle.metadata().map_err(io_failure)?.len();
        if source_len != self.bytes {
            return Err(Failure::Corrupt);
        }
        let cloned = if clone_file(&dest, &self.file_handle)? {
            if dest.metadata().map_err(io_failure)?.len() != source_len {
                return Err(Failure::Corrupt);
            }
            true
        } else {
            copy_exact(&self.file_handle, &mut dest, source_len)?;
            if dest.metadata().map_err(io_failure)?.len() != source_len {
                return Err(Failure::Corrupt);
            }
            false
        };
        dest.sync_all().map_err(io_failure)?;
        dir_handle.sync_all().map_err(io_failure)?;
        let (root_handle, _) = open_dir(root)?;
        root_handle.sync_all().map_err(io_failure)?;
        self.check()?;
        let file_meta = dest.metadata().map_err(io_failure)?;
        let binding = Catalog {
            dir: dir.to_path_buf(),
            file,
            dir_handle,
            file_handle: dest,
            dir_id,
            file_id: identity(&file_meta),
            bytes: source_len,
            modified: file_meta.modified().map_err(io_failure)?,
        };
        binding.check()?;
        Ok(Fork {
            dir: dir.to_path_buf(),
            id,
            binding,
            bytes: source_len,
            cloned,
        })
    }
}

pub(in crate::quorum::replica) fn selected(root: &Path, id: Option<&str>) -> Result<PathBuf> {
    let Some(id) = id else {
        return Ok(root.join("view"));
    };
    if id.len() != 32
        || !id
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(Failure::Invalid);
    }
    Ok(root.join(format!("view-{id}")))
}

fn random_id() -> Result<String> {
    let mut bytes = [0u8; 16];
    File::open("/dev/urandom")
        .map_err(io_failure)?
        .read_exact(&mut bytes)
        .map_err(io_failure)?;
    use std::fmt::Write as _;
    let mut id = String::with_capacity(32);
    for byte in bytes {
        let _ = write!(id, "{byte:02x}");
    }
    Ok(id)
}

fn clone_file(dest: &File, source: &File) -> Result<bool> {
    #[cfg(not(any(target_arch = "sparc", target_arch = "sparc64")))]
    let attempt = || rustix::fs::ioctl_ficlone(dest, source);
    #[cfg(any(target_arch = "sparc", target_arch = "sparc64"))]
    let attempt = || {
        let _ = (dest, source);
        Err(Errno::OPNOTSUPP)
    };
    #[cfg(test)]
    let attempt = || CLONE_ERROR.take().map_or_else(attempt, Err);
    match attempt() {
        Ok(()) => Ok(true),
        Err(Errno::OPNOTSUPP | Errno::NOTTY) => Ok(false),
        Err(error) => Err(crate::Error::Storage(format!("clone serving catalog: {error}")).into()),
    }
}

fn copy_exact(source: &File, dest: &mut File, bytes: u64) -> Result<()> {
    const CHUNK: u64 = 1 << 20;
    let mut buffer = vec![0u8; CHUNK as usize];
    let mut offset = 0u64;
    while offset < bytes {
        let want = (bytes - offset).min(CHUNK) as usize;
        let read = source
            .read_at(&mut buffer[..want], offset)
            .map_err(io_failure)?;
        if read == 0 {
            return Err(Failure::Corrupt);
        }
        dest.write_all(&buffer[..read]).map_err(io_failure)?;
        offset += read as u64;
    }
    Ok(())
}
