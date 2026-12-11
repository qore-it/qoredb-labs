//! Private cursor directory: exclusive lock, atomic replacement, owned cleanup.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use rustix::fs::{self as linux_fs, AtFlags, FlockOperation, Mode, OFlags};
use rustix::io::Errno;

use crate::import::Stop;

use super::schema::Cursor;
use super::{CURSOR_FILE, LOCK_FILE, MAX_CURSOR_BYTES, SPOOL_PREFIX, TEMP_FILE};

#[derive(Debug)]
pub struct CursorDir {
    pub path: PathBuf,
    pub(crate) dir: File,
}

impl CursorDir {
    pub fn open_or_create(path: &str, forbidden: &[&Path]) -> Result<Self, Stop> {
        if path.is_empty() {
            return Err(Stop::new("cursor_dir_invalid", "CURSOR_DIR is empty"));
        }
        let named = Path::new(path);
        let canonical = match fs::symlink_metadata(named) {
            Ok(metadata) => {
                check_existing(&metadata)?;
                let canonical = fs::canonicalize(named).map_err(|error| {
                    Stop::new("cursor_dir_invalid", format!("cursor directory: {error}"))
                })?;
                check_disjoint(&canonical, forbidden)?;
                canonical
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                create_private(named, forbidden)?
            }
            Err(error) => {
                return Err(Stop::new(
                    "cursor_dir_invalid",
                    format!("cannot stat cursor directory: {error}"),
                ));
            }
        };
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let dir = match linux_fs::open(&canonical, flags, Mode::empty()) {
            Ok(fd) => File::from(fd),
            Err(error) => {
                return Err(Stop::new(
                    "cursor_dir_invalid",
                    format!("cannot open cursor directory: {error}"),
                ));
            }
        };
        let metadata = dir
            .metadata()
            .map_err(|error| Stop::new("cursor_dir_invalid", error.to_string()))?;
        if !metadata.is_dir() || metadata.mode() & 0o077 != 0 {
            return Err(Stop::new(
                "cursor_dir_not_private",
                "cursor directory must be a real directory with no group/other permissions",
            ));
        }
        check_disjoint(&canonical, forbidden)?;
        Ok(Self {
            path: canonical,
            dir,
        })
    }

    /// `--start` may only initialize a directory with no cursor state at all.
    /// Existing valid, corrupt or interrupted state is never replaced.
    pub fn assert_startable(&self) -> Result<(), Stop> {
        self.assert_absent(
            CURSOR_FILE,
            "cursor_present",
            "CURSOR_DIR already contains a cursor; choose a fresh directory",
        )?;
        self.assert_absent(
            TEMP_FILE,
            "cursor_interrupted",
            "CURSOR_DIR contains an interrupted cursor write; choose a fresh directory",
        )?;
        let entries = fs::read_dir(&self.path).map_err(|error| {
            Stop::new(
                "cursor_unreadable",
                format!("cannot list cursor directory: {error}"),
            )
        })?;
        for entry in entries {
            let entry = entry.map_err(|error| {
                Stop::new(
                    "cursor_unreadable",
                    format!("cannot list cursor directory: {error}"),
                )
            })?;
            let name = entry.file_name();
            if name.to_string_lossy().starts_with(SPOOL_PREFIX) {
                return Err(Stop::new(
                    "cursor_interrupted",
                    "CURSOR_DIR contains an interrupted spool; choose a fresh directory",
                ));
            }
        }
        Ok(())
    }

    fn assert_absent(
        &self,
        name: &str,
        class: &'static str,
        message: &'static str,
    ) -> Result<(), Stop> {
        match fs::symlink_metadata(self.path.join(name)) {
            Ok(_) => Err(Stop::new(class, message)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(Stop::new(
                "cursor_unreadable",
                format!("cannot inspect cursor directory: {error}"),
            )),
        }
    }

    pub fn lock(&self) -> Result<File, Stop> {
        let flags = OFlags::RDWR | OFlags::CREATE | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let file = match linux_fs::openat(&self.dir, LOCK_FILE, flags, Mode::RUSR | Mode::WUSR) {
            Ok(fd) => File::from(fd),
            Err(error) => {
                return Err(Stop::new(
                    "cursor_lock_failed",
                    format!("cannot open cursor lock: {error}"),
                ));
            }
        };
        match linux_fs::flock(&file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(file),
            Err(error) if error == Errno::WOULDBLOCK || error == Errno::AGAIN => Err(Stop::new(
                "cursor_locked",
                "another import holds the cursor lock",
            )),
            Err(error) => Err(Stop::new(
                "cursor_lock_failed",
                format!("cannot lock cursor directory: {error}"),
            )),
        }
    }

    pub fn load(&self) -> Result<Option<Cursor>, Stop> {
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        let file = match linux_fs::openat(&self.dir, CURSOR_FILE, flags, Mode::empty()) {
            Ok(fd) => File::from(fd),
            Err(Errno::NOENT) => return Ok(None),
            Err(error) => {
                return Err(Stop::new(
                    "cursor_unreadable",
                    format!("cannot open cursor: {error}"),
                ));
            }
        };
        let metadata = file
            .metadata()
            .map_err(|error| Stop::new("cursor_unreadable", error.to_string()))?;
        if !metadata.is_file() {
            return Err(Stop::new(
                "cursor_unreadable",
                "cursor is not a regular file",
            ));
        }
        if metadata.len() > MAX_CURSOR_BYTES {
            return Err(Stop::new(
                "cursor_invalid",
                format!("cursor exceeds {MAX_CURSOR_BYTES} bytes"),
            ));
        }
        let mut raw = Vec::new();
        (&file)
            .take(MAX_CURSOR_BYTES + 1)
            .read_to_end(&mut raw)
            .map_err(|error| Stop::new("cursor_unreadable", error.to_string()))?;
        if raw.len() as u64 > MAX_CURSOR_BYTES {
            return Err(Stop::new(
                "cursor_invalid",
                format!("cursor exceeds {MAX_CURSOR_BYTES} bytes"),
            ));
        }
        let cursor: Cursor = serde_json::from_slice(&raw).map_err(|error| {
            Stop::new(
                "cursor_invalid",
                format!("cursor is not valid JSON: {error}"),
            )
        })?;
        cursor.validate_shape()?;
        Ok(Some(cursor))
    }

    pub fn write(&self, cursor: &mut Cursor) -> Result<(), Stop> {
        cursor.seal()?;
        let mut body = serde_json::to_vec(cursor)
            .map_err(|error| Stop::new("cursor_write_failed", error.to_string()))?;
        if body.len() as u64 > MAX_CURSOR_BYTES {
            return Err(Stop::new(
                "cursor_write_failed",
                "serialized cursor exceeds its size limit",
            ));
        }
        body.push(b'\n');
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::TRUNC | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let mut temp = match linux_fs::openat(&self.dir, TEMP_FILE, flags, Mode::RUSR | Mode::WUSR)
        {
            Ok(fd) => File::from(fd),
            Err(error) => {
                return Err(Stop::new(
                    "cursor_write_failed",
                    format!("cannot create cursor temp file: {error}"),
                ));
            }
        };
        let result = (|| -> Result<(), Stop> {
            temp.write_all(&body)
                .and_then(|()| temp.flush())
                .map_err(|error| Stop::new("cursor_write_failed", error.to_string()))?;
            linux_fs::fsync(&temp)
                .map_err(|error| Stop::new("cursor_write_failed", error.to_string()))?;
            drop(temp);
            linux_fs::renameat(&self.dir, TEMP_FILE, &self.dir, CURSOR_FILE).map_err(|error| {
                Stop::new(
                    "cursor_write_failed",
                    format!("cannot replace cursor: {error}"),
                )
            })?;
            linux_fs::fsync(&self.dir)
                .map_err(|error| Stop::new("cursor_write_failed", error.to_string()))?;
            Ok(())
        })();
        if result.is_err() {
            let _ = linux_fs::unlinkat(&self.dir, TEMP_FILE, AtFlags::empty());
        }
        result
    }

    /// Remove only our own stale spool and temp files. Unknown operator files
    /// are left alone; symlinks are not followed or removed.
    pub fn cleanup_owned_files(&self) -> Result<u64, Stop> {
        let entries = fs::read_dir(&self.path).map_err(|error| {
            Stop::new(
                "spool_cleanup_failed",
                format!("cannot list cursor directory: {error}"),
            )
        })?;
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| {
                Stop::new(
                    "spool_cleanup_failed",
                    format!("cannot list cursor directory: {error}"),
                )
            })?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(SPOOL_PREFIX) || name == TEMP_FILE {
                names.push(name);
            }
        }
        let mut removed = 0u64;
        for name in names {
            let metadata = match fs::symlink_metadata(self.path.join(&name)) {
                Ok(metadata) => metadata,
                Err(_) => continue,
            };
            if !metadata.is_file() || metadata.file_type().is_symlink() {
                continue;
            }
            linux_fs::unlinkat(&self.dir, name.as_str(), AtFlags::empty()).map_err(|error| {
                Stop::new(
                    "spool_cleanup_failed",
                    format!("cannot remove stale owned file: {error}"),
                )
            })?;
            removed += 1;
        }
        Ok(removed)
    }

    pub fn create_spool(&self, name: &str) -> Result<File, Stop> {
        let flags =
            OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        linux_fs::openat(&self.dir, name, flags, Mode::RUSR | Mode::WUSR)
            .map(File::from)
            .map_err(|error| {
                Stop::new(
                    "spool_unavailable",
                    format!("cannot create private spool: {error}"),
                )
            })
    }

    pub fn open_spool(&self, name: &str) -> Result<File, Stop> {
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        linux_fs::openat(&self.dir, name, flags, Mode::empty())
            .map(File::from)
            .map_err(|error| {
                Stop::new(
                    "spool_unavailable",
                    format!("cannot open private spool: {error}"),
                )
            })
    }

    pub fn read_byte_at(&self, file: &File, offset: u64) -> Result<u8, Stop> {
        let mut file = file
            .try_clone()
            .map_err(|error| Stop::new("spool_unavailable", error.to_string()))?;
        file.seek(SeekFrom::Start(offset))
            .map_err(|error| Stop::new("spool_unavailable", error.to_string()))?;
        let mut byte = [0u8; 1];
        file.read_exact(&mut byte)
            .map_err(|error| Stop::new("spool_unavailable", error.to_string()))?;
        Ok(byte[0])
    }
}

fn check_existing(metadata: &std::fs::Metadata) -> Result<(), Stop> {
    if metadata.file_type().is_symlink() {
        return Err(Stop::new(
            "cursor_dir_invalid",
            "cursor directory is a symbolic link",
        ));
    }
    if !metadata.is_dir() {
        return Err(Stop::new(
            "cursor_dir_invalid",
            "cursor path is not a directory",
        ));
    }
    if metadata.mode() & 0o077 != 0 {
        return Err(Stop::new(
            "cursor_dir_not_private",
            "cursor directory must not grant group or other permissions",
        ));
    }
    Ok(())
}

fn create_private(named: &Path, forbidden: &[&Path]) -> Result<PathBuf, Stop> {
    let parent = named
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let parent = fs::canonicalize(parent).map_err(|error| {
        Stop::new(
            "cursor_dir_invalid",
            format!("cursor parent must exist: {error}"),
        )
    })?;
    let name = named
        .file_name()
        .filter(|name| *name != "." && *name != "..")
        .ok_or_else(|| Stop::new("cursor_dir_invalid", "cursor path has no usable name"))?;
    let prospective = parent.join(name);
    check_disjoint(&prospective, forbidden)?;
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&prospective)
        .map_err(|error| {
            Stop::new(
                "cursor_dir_invalid",
                format!("cannot create cursor directory: {error}"),
            )
        })?;
    fs::set_permissions(&prospective, fs::Permissions::from_mode(0o700)).map_err(|error| {
        Stop::new(
            "cursor_dir_invalid",
            format!("cannot set cursor directory mode: {error}"),
        )
    })?;
    if let Ok(directory) = File::open(&parent) {
        let _ = directory.sync_all();
    }
    fs::canonicalize(&prospective)
        .map_err(|error| Stop::new("cursor_dir_invalid", error.to_string()))
}

fn check_disjoint(path: &Path, forbidden: &[&Path]) -> Result<(), Stop> {
    for other in forbidden {
        if path.starts_with(other) || other.starts_with(path) {
            return Err(Stop::new(
                "cursor_dir_inside_store",
                format!(
                    "cursor directory {} overlaps the store or manifest source tree {}",
                    path.display(),
                    other.display()
                ),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    #[test]
    fn private_directory_and_exclusive_lock() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("cursor");
        let dir = CursorDir::open_or_create(path.to_str().unwrap(), &[]).unwrap();
        assert_eq!(dir.path.metadata().unwrap().mode() & 0o777, 0o700);
        let first = dir.lock().unwrap();
        assert!(matches!(dir.lock().unwrap_err().class, "cursor_locked"));
        drop(first);
        let _second = dir.lock().unwrap();

        let non_private = temp.path().join("shared");
        fs::create_dir(&non_private).unwrap();
        fs::set_permissions(&non_private, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            CursorDir::open_or_create(non_private.to_str().unwrap(), &[])
                .unwrap_err()
                .class,
            "cursor_dir_not_private"
        );
    }
}
