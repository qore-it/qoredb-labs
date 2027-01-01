#[cfg(test)]
use std::cell::RefCell;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use redb::{Builder, DatabaseError, ReadOnlyDatabase};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use rustix::io::Errno;
use sha2::{Digest, Sha256};

use crate::{Error, Result};

const COPY_BUFFER_BYTES: usize = 1024 * 1024;
const INSPECT_CACHE_BYTES: usize = 8 * 1024 * 1024;
const STAGING_ATTEMPTS: u64 = 32;

static STAGING_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
pub(super) mod progress;

#[cfg(test)]
thread_local! {
    static AFTER_FIRST_BUFFER: RefCell<Option<Box<dyn FnOnce()>>> =
        const { RefCell::new(None) };
}

#[cfg(test)]
pub(super) fn after_first_buffer(callback: impl FnOnce() + 'static) {
    AFTER_FIRST_BUFFER.with(|slot| *slot.borrow_mut() = Some(Box::new(callback)));
}

#[cfg(test)]
fn fire_after_first_buffer() {
    let callback = AFTER_FIRST_BUFFER.with(|slot| slot.borrow_mut().take());
    if let Some(callback) = callback {
        callback();
    }
}

/// A descriptor pinned before inspection and held through the byte stream.
///
/// Opening `path` separately for the redb lock and for the copy would let a
/// cooperating rename between those opens select a different inode. This opens
/// once with `O_NOFOLLOW`, checks the descriptor against the path before and
/// after opening, and exposes the same descriptor to both operations.
pub(super) struct PinnedStore {
    file: File,
}

impl PinnedStore {
    pub(super) fn open(path: &Path) -> Result<Self> {
        let before = fs::symlink_metadata(path)?;
        if !before.file_type().is_file() || before.nlink() != 1 {
            return Err(Error::Invalid("store file must be regular with one link"));
        }
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
            .open(path)?;
        let opened = file.metadata()?;
        let after = fs::symlink_metadata(path)?;
        if !opened.file_type().is_file()
            || opened.nlink() != 1
            || before.dev() != opened.dev()
            || before.ino() != opened.ino()
            || after.dev() != opened.dev()
            || after.ino() != opened.ino()
        {
            return Err(Error::Invalid("store path identity changed while opening"));
        }
        Ok(Self { file })
    }

    pub(super) fn file(&self) -> &File {
        &self.file
    }

    pub(super) fn len(&self) -> Result<u64> {
        Ok(self.file.metadata()?.len())
    }
}

pub(super) fn open_read_only(pinned: &PinnedStore) -> Result<ReadOnlyDatabase> {
    let path = format!("/proc/self/fd/{}", pinned.file.as_raw_fd());
    let mut builder = Builder::new();
    builder.set_cache_size(INSPECT_CACHE_BYTES);
    match builder.open_read_only(path) {
        Ok(database) => Ok(database),
        Err(DatabaseError::DatabaseAlreadyOpen) => Err(Error::Invalid("store is open")),
        Err(DatabaseError::RepairAborted) => Err(Error::Corrupt("store needs repair")),
        Err(DatabaseError::UpgradeRequired(_)) => Err(Error::Unsupported("store format")),
        Err(DatabaseError::TransactionInProgress) => {
            Err(Error::Storage("write transaction in progress".to_owned()))
        }
        Err(error) => Err(Error::Storage(error.to_string())),
    }
}

pub(super) fn stream(
    mut input: impl Read,
    max_bytes: u64,
    mut sink: Option<&mut File>,
) -> Result<(u64, [u8; 32])> {
    let mut buffer = vec![0u8; COPY_BUFFER_BYTES];
    let mut hasher = Sha256::new();
    #[cfg(test)]
    let mut syncer = progress::Syncer::start(sink.as_deref())?;
    #[cfg(test)]
    let mut first_buffer = true;
    let mut total = 0u64;
    loop {
        let chunk = &mut buffer[..];
        #[cfg(test)]
        let chunk = if sink.is_some() {
            &mut chunk[..progress::before_buffer(total)]
        } else {
            chunk
        };
        let read = input.read(chunk)?;
        if read == 0 {
            break;
        }
        total = total
            .checked_add(read as u64)
            .ok_or(Error::Limit("physical byte count overflow"))?;
        if total > max_bytes {
            return Err(Error::Limit("physical byte cap exceeded"));
        }
        hasher.update(&buffer[..read]);
        if let Some(output) = sink.as_mut() {
            output.write_all(&buffer[..read])?;
            #[cfg(test)]
            progress::completed(total);
            #[cfg(test)]
            syncer.due(total, output)?;
            #[cfg(test)]
            if first_buffer && read == buffer.len() {
                first_buffer = false;
                fire_after_first_buffer();
            }
        }
    }
    #[cfg(test)]
    syncer.finish()?;
    Ok((total, hasher.finalize().into()))
}

/// Copy input in bounded chunks without hashing, enforcing the same cap.
/// Used for a staging payload that is hashed only after it is transformed.
pub(super) fn copy_capped(mut input: impl Read, max_bytes: u64, output: &mut File) -> Result<u64> {
    let mut buffer = vec![0u8; COPY_BUFFER_BYTES];
    let mut total = 0u64;
    loop {
        let read = input.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        total = total
            .checked_add(read as u64)
            .ok_or(Error::Limit("physical byte count overflow"))?;
        if total > max_bytes {
            return Err(Error::Limit("physical byte cap exceeded"));
        }
        output.write_all(&buffer[..read])?;
    }
    Ok(total)
}

pub(super) fn publish_no_replace(staging: &Path, destination: &Path) -> Result<()> {
    renameat_with(CWD, staging, CWD, destination, RenameFlags::NOREPLACE).map_err(|error| {
        if error == Errno::EXIST {
            Error::Invalid("restore destination already exists")
        } else {
            Error::Storage(format!("atomic restore publish failed: {error}"))
        }
    })
}

pub(super) fn ensure(condition: bool, error: Error) -> Result<()> {
    if condition { Ok(()) } else { Err(error) }
}

pub(super) fn ensure_outside(outer: &Path, inner: &Path, reason: &'static str) -> Result<()> {
    let outer = fs::canonicalize(outer)?;
    let parent = fs::canonicalize(parent_dir(inner))?;
    let inner = parent.join(inner.file_name().unwrap_or_default());
    ensure(!inner.starts_with(outer), Error::Invalid(reason))
}

pub(super) fn ensure_real_dir(path: &Path) -> Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(Error::Invalid("directory does not exist"));
        }
        Err(error) => return Err(error.into()),
    };
    if !metadata.file_type().is_dir() {
        return Err(Error::Invalid(
            "path must be a real directory, not a symlink",
        ));
    }
    Ok(())
}

pub(super) fn ensure_only_entries(dir: &Path, allowed: &[&str]) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .to_str()
            .ok_or(Error::Invalid("directory contains a non-UTF-8 entry"))?
            .to_owned();
        if !allowed.contains(&name.as_str()) {
            return Err(Error::Invalid("directory contains unexpected entries"));
        }
        inspect_regular_file(&entry.path())?;
    }
    Ok(())
}

fn inspect_regular_file(path: &Path) -> Result<fs::Metadata> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(Error::Invalid("required store file is missing"));
        }
        Err(error) => return Err(error.into()),
    };
    if !metadata.file_type().is_file() {
        return Err(Error::Invalid(
            "store file must be a regular file, not a symlink",
        ));
    }
    if metadata.nlink() > 1 {
        return Err(Error::Invalid("store file has multiple hard links"));
    }
    Ok(metadata)
}

pub(super) fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(Error::Invalid("backup manifest is missing"));
        }
        Err(error) => return Err(error.into()),
    };
    if !metadata.file_type().is_file() {
        return Err(Error::Invalid("manifest must be a regular file"));
    }
    if metadata.len() > limit {
        return Err(Error::Limit("manifest exceeds its byte bound"));
    }
    let file = File::open(path)?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(Error::Limit("manifest exceeds its byte bound"));
    }
    Ok(bytes)
}

pub(super) fn create_fresh_dir(path: &Path) -> Result<()> {
    let parent = parent_dir(path);
    ensure_real_dir(parent)?;
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(Error::Invalid("destination already exists"));
        }
        Err(error) => return Err(error.into()),
    }
    if let Err(error) = sync_dir(parent) {
        let _ = fs::remove_dir(path);
        return Err(error);
    }
    Ok(())
}

pub(super) fn create_staging_dir(parent: &Path, name: &OsStr) -> Result<PathBuf> {
    for _ in 0..STAGING_ATTEMPTS {
        let sequence = STAGING_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(
            ".{}.qoredb-restore-{}-{sequence}",
            name.to_string_lossy(),
            std::process::id()
        ));
        match fs::DirBuilder::new().mode(0o700).create(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(Error::Invalid(
        "could not create a fresh restore staging directory",
    ))
}

pub(super) fn parent_dir(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

pub(super) fn sync_dir(path: &Path) -> Result<()> {
    File::open(path)?.sync_all()?;
    Ok(())
}

pub(super) fn sync_file(path: &Path) -> Result<()> {
    File::open(path)?.sync_all()?;
    Ok(())
}

pub(super) fn encode_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

pub(super) fn decode_hex(text: &str) -> Result<[u8; 32]> {
    let bytes = text.as_bytes();
    if bytes.len() != 64 {
        return Err(Error::Corrupt("manifest checksum must be 32 bytes of hex"));
    }
    let mut digest = [0u8; 32];
    for (index, pair) in bytes.as_chunks::<2>().0.iter().enumerate() {
        let high = nibble(pair[0]).ok_or(Error::Corrupt("manifest checksum is not hex"))?;
        let low = nibble(pair[1]).ok_or(Error::Corrupt("manifest checksum is not hex"))?;
        digest[index] = (high << 4) | low;
    }
    Ok(digest)
}

fn nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CommitRequest, Mutation, Operation, Store, StoreOptions};
    use std::io::Seek;

    fn request(id: &str, entity: &str, payload: &str) -> CommitRequest {
        CommitRequest {
            request_id: id.to_owned(),
            mutations: vec![Mutation {
                entity: entity.to_owned(),
                event_time: None,
                operation: Operation::Put {
                    payload: payload.to_owned(),
                },
            }],
        }
    }

    #[test]
    fn pinned_descriptor_keeps_lock_and_stream_on_the_selected_inode() {
        let temp = tempfile::tempdir().unwrap();
        let a = temp.path().join("a");
        let b = temp.path().join("b");
        let mut first = Store::create(&a, StoreOptions::default()).unwrap();
        first
            .commit(&request("a", "doc/a", &"a".repeat(4096)))
            .unwrap();
        let info_a = first.info().unwrap();
        drop(first);
        let mut second = Store::create(&b, StoreOptions::default()).unwrap();
        second.commit(&request("b", "doc/b", "b")).unwrap();
        let info_b = second.info().unwrap();
        drop(second);

        let pinned = PinnedStore::open(&a.join("store.qdb")).unwrap();
        let pinned_len = pinned.len().unwrap();
        let (_, expected) = stream(pinned.file(), u64::MAX, None).unwrap();
        let mut reader = pinned.file();
        reader.seek(std::io::SeekFrom::Start(0)).unwrap();
        fs::rename(b.join("store.qdb"), a.join("store.qdb")).unwrap();

        let locked = open_read_only(&pinned).unwrap();
        assert_eq!(crate::inspect(&locked).unwrap(), info_a);
        assert_ne!(info_a, info_b);
        let (streamed, digest) = stream(pinned.file(), u64::MAX, None).unwrap();
        assert_eq!(streamed, pinned_len);
        assert_eq!(digest, expected);
    }

    #[test]
    fn atomic_publish_refuses_to_replace_an_empty_directory() {
        let temp = tempfile::tempdir().unwrap();
        let staging = temp.path().join("staging");
        fs::create_dir(&staging).unwrap();
        fs::write(staging.join("store.qdb"), b"payload").unwrap();
        let destination = temp.path().join("destination");
        fs::create_dir(&destination).unwrap();

        let error = publish_no_replace(&staging, &destination).unwrap_err();
        assert!(matches!(error, Error::Invalid(_)), "{error}");
        assert!(staging.exists());
        assert_eq!(fs::read_dir(&destination).unwrap().count(), 0);
    }

    #[test]
    fn atomic_publish_moves_a_fresh_directory() {
        let temp = tempfile::tempdir().unwrap();
        let staging = temp.path().join("staging");
        fs::create_dir(&staging).unwrap();
        fs::write(staging.join("store.qdb"), b"payload").unwrap();
        let destination = temp.path().join("destination");

        publish_no_replace(&staging, &destination).unwrap();
        assert!(!staging.exists());
        assert_eq!(fs::read(destination.join("store.qdb")).unwrap(), b"payload");
    }
}
