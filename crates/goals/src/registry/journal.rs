//! Deterministic append-only storage for the registry's two small ledgers.

use std::fs::{File, Metadata, TryLockError};
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use rustix::fs::{
    AtFlags, CWD, Dir, FileType, Mode, OFlags, RenameFlags, openat, renameat_with, statat, unlinkat,
};
use rustix::io::Errno;

use super::EMPTY;
use crate::GoalError;
use crate::canonical::{is_sha256, sha256_hex};

mod init;

const MAX_ENTRIES: usize = 4_096;
const MAX_ENTRY_BYTES: usize = 64 * 1024;
const MAX_TOTAL_BYTES: usize = 16 * 1024 * 1024;
const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);
const ENTRY_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK)
    .union(OFlags::CLOEXEC);

fn invalid(message: impl Into<String>) -> GoalError {
    GoalError::Invalid(message.into())
}

fn io_error(error: Errno) -> GoalError {
    GoalError::Io(error.into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    dev: u64,
    ino: u64,
    len: u64,
    mtime: i64,
    mtime_nsec: i64,
    ctime: i64,
    ctime_nsec: i64,
    nlink: u64,
    mode: u32,
}

fn stamp(meta: &Metadata) -> Stamp {
    Stamp {
        dev: meta.dev(),
        ino: meta.ino(),
        len: meta.len(),
        mtime: meta.mtime(),
        mtime_nsec: meta.mtime_nsec(),
        ctime: meta.ctime(),
        ctime_nsec: meta.ctime_nsec(),
        nlink: meta.nlink(),
        mode: meta.mode(),
    }
}

fn open_dir(path: &Path) -> Result<File, GoalError> {
    // Do not let a trailing slash implicitly follow a symlink.
    let normalized = path.components().collect::<std::path::PathBuf>();
    let fd = openat(CWD, &normalized, DIR_FLAGS, Mode::empty()).map_err(|error| {
        if error == Errno::NOENT {
            GoalError::NotFound(format!("ledger {} does not exist", path.display()))
        } else {
            invalid(format!(
                "ledger {} is not a real directory: {error}",
                path.display()
            ))
        }
    })?;
    Ok(File::from(fd))
}

struct Lock<'a>(&'a File);

impl Drop for Lock<'_> {
    fn drop(&mut self) {
        // A concurrently spawned child might still hold an inherited descriptor.
        let _ = self.0.unlock();
    }
}

fn acquire_shared<'a>(dir: &'a File, path: &Path) -> Result<Lock<'a>, GoalError> {
    match dir.try_lock_shared() {
        Ok(()) => Ok(Lock(dir)),
        Err(TryLockError::WouldBlock) => Err(invalid(format!(
            "ledger {} is locked; refusing an inconsistent read",
            path.display()
        ))),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

fn acquire_exclusive<'a>(dir: &'a File, path: &Path) -> Result<Lock<'a>, GoalError> {
    match dir.try_lock() {
        Ok(()) => Ok(Lock(dir)),
        Err(TryLockError::WouldBlock) => Err(invalid(format!(
            "ledger {} is locked by another writer",
            path.display()
        ))),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

fn parse_entry_name(name: &str) -> Result<usize, GoalError> {
    let stem = name
        .strip_suffix(".json")
        .ok_or_else(|| invalid(format!("unexpected ledger file {name}")))?;
    if stem.len() != 8 || !stem.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid(format!("unexpected ledger file {name}")));
    }
    let sequence: usize = stem
        .parse()
        .map_err(|_| invalid(format!("unexpected ledger file {name}")))?;
    if sequence == 0 || sequence > MAX_ENTRIES || format!("{sequence:08}.json") != name {
        return Err(invalid(format!("unexpected ledger file {name}")));
    }
    Ok(sequence)
}

fn list_entries(dir: &File) -> Result<Vec<(usize, String)>, GoalError> {
    let stream = Dir::read_from(dir).map_err(io_error)?;
    let mut entries = Vec::new();
    for item in stream {
        let item = item.map_err(io_error)?;
        let name = item
            .file_name()
            .to_str()
            .map_err(|_| invalid("ledger file name is not valid UTF-8"))?;
        if name == "." || name == ".." {
            continue;
        }
        let sequence = parse_entry_name(name)?;
        if entries.len() >= MAX_ENTRIES {
            return Err(invalid("ledger exceeds the entry bound"));
        }
        entries.push((sequence, name.to_owned()));
    }
    entries.sort_by_key(|(sequence, _)| *sequence);
    for (index, (sequence, _)) in entries.iter().enumerate() {
        if *sequence != index + 1 {
            return Err(invalid(format!(
                "ledger sequence gap: expected {}, found {}",
                index + 1,
                sequence
            )));
        }
    }
    Ok(entries)
}

fn open_entry(dir: &File, name: &str) -> Result<File, GoalError> {
    let stat = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)
        .map_err(|error| invalid(format!("ledger entry {name} changed during read: {error}")))?;
    if !FileType::from_raw_mode(stat.st_mode).is_file() {
        return Err(invalid(format!(
            "ledger entry {name} is not a regular file"
        )));
    }
    let fd = openat(dir, name, ENTRY_FLAGS, Mode::empty())
        .map_err(|error| invalid(format!("ledger entry {name} is unreadable: {error}")))?;
    Ok(File::from(fd))
}

struct ReadEntry {
    name: String,
    initial: Stamp,
    bytes: Vec<u8>,
}

fn read_locked(dir: &File) -> Result<(Vec<Vec<u8>>, String), GoalError> {
    let dir_initial = stamp(&dir.metadata()?);
    let names = list_entries(dir)?;
    let mut entries = Vec::with_capacity(names.len());
    let mut total = 0usize;
    for (_, name) in &names {
        let file = open_entry(dir, name)?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.nlink() != 1 {
            return Err(invalid(format!(
                "ledger entry {name} must be a regular non-hardlinked file"
            )));
        }
        let initial = stamp(&meta);
        if meta.len() > MAX_ENTRY_BYTES as u64 {
            return Err(invalid(format!(
                "ledger entry {name} exceeds the entry bound"
            )));
        }
        let len = usize::try_from(meta.len())
            .map_err(|_| invalid(format!("ledger entry {name} length overflows")))?;
        total = total
            .checked_add(len)
            .ok_or_else(|| invalid("ledger byte total overflows"))?;
        if total > MAX_TOTAL_BYTES {
            return Err(invalid("ledger exceeds the total byte bound"));
        }
        let mut bytes = Vec::with_capacity(len);
        (&file)
            .take(meta.len() + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| invalid(format!("ledger entry {name} read failed: {error}")))?;
        if bytes.len() as u64 != meta.len() || stamp(&file.metadata()?) != initial {
            return Err(invalid(format!("ledger entry {name} changed during read")));
        }
        if bytes.is_empty() || !bytes.ends_with(b"\n") {
            return Err(invalid(format!(
                "ledger entry {name} is not newline-terminated bytes"
            )));
        }
        entries.push(ReadEntry {
            name: name.clone(),
            initial,
            bytes,
        });
    }
    if stamp(&dir.metadata()?) != dir_initial {
        return Err(invalid("ledger directory changed during read"));
    }
    let names_after = list_entries(dir)?;
    if names_after != names {
        return Err(invalid("ledger directory listing changed during read"));
    }
    for entry in &entries {
        let file = open_entry(dir, &entry.name)?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.nlink() != 1 || stamp(&meta) != entry.initial {
            return Err(invalid(format!(
                "ledger entry {} changed during read",
                entry.name
            )));
        }
    }
    if stamp(&dir.metadata()?) != dir_initial {
        return Err(invalid("ledger directory changed during read"));
    }
    let head = match entries.last() {
        Some(entry) => sha256_hex(&entry.bytes),
        None => EMPTY.to_string(),
    };
    Ok((entries.into_iter().map(|entry| entry.bytes).collect(), head))
}

pub(super) fn read(path: &Path) -> Result<Vec<Vec<u8>>, GoalError> {
    let dir = open_dir(path)?;
    let _lock = acquire_shared(&dir, path)?;
    let (entries, _) = read_locked(&dir)?;
    Ok(entries)
}

fn validate_expected(expected: &str) -> Result<(), GoalError> {
    if expected == EMPTY || is_sha256(expected) {
        Ok(())
    } else {
        Err(invalid(
            "expected ledger head must be \"empty\" or a lowercase SHA-256 digest",
        ))
    }
}

fn discard_temp(dir: &File, temp: &str, original: GoalError) -> GoalError {
    match unlinkat(dir, temp, AtFlags::empty()) {
        Ok(()) => {
            let _ = dir.sync_all();
            original
        }
        Err(error) => invalid(format!(
            "{original}; also failed to remove ledger temporary {temp}: {error}; inspect before retrying"
        )),
    }
}

fn publish(dir: &File, name: &str, sequence: usize, bytes: &[u8]) -> Result<(), GoalError> {
    let temp = format!(".tmp-{sequence:08}-{}", std::process::id());
    let fd = openat(
        dir,
        &temp,
        OFlags::WRONLY
            .union(OFlags::CREATE)
            .union(OFlags::EXCL)
            .union(OFlags::NOFOLLOW)
            .union(OFlags::CLOEXEC),
        Mode::from_raw_mode(0o600),
    )
    .map_err(|error| {
        if error == Errno::EXIST {
            invalid(format!(
                "ledger temporary {temp} already exists; inspect before retrying"
            ))
        } else {
            io_error(error)
        }
    })?;
    let mut file = File::from(fd);
    if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        return Err(discard_temp(dir, &temp, error.into()));
    }
    drop(file);
    match renameat_with(dir, &temp, dir, name, RenameFlags::NOREPLACE) {
        Ok(()) => {}
        Err(error) if error == Errno::EXIST => {
            return Err(discard_temp(
                dir,
                &temp,
                invalid(format!("ledger entry {name} already exists")),
            ));
        }
        Err(error) => {
            return Err(discard_temp(dir, &temp, io_error(error)));
        }
    }
    dir.sync_all().map_err(|error| {
        invalid(format!(
            "published {name} but ledger directory sync failed: {error}; inspect before retrying"
        ))
    })
}

fn append_locked(
    dir: &File,
    expected: &str,
    build: impl FnOnce(&[Vec<u8>]) -> Result<Vec<u8>, GoalError>,
) -> Result<String, GoalError> {
    let (entries, head) = read_locked(dir)?;
    if head != expected {
        return Err(invalid(format!(
            "ledger head mismatch: expected {expected}, found {head}"
        )));
    }
    if entries.len() >= MAX_ENTRIES {
        return Err(invalid("ledger is full"));
    }
    let existing_total = entries
        .iter()
        .try_fold(0usize, |total, entry| total.checked_add(entry.len()))
        .ok_or_else(|| invalid("ledger byte total overflows"))?;
    let bytes = build(&entries)?;
    if bytes.is_empty() || bytes.len() > MAX_ENTRY_BYTES || !bytes.ends_with(b"\n") {
        return Err(invalid(
            "next ledger entry must be nonempty newline-terminated bytes within the entry bound",
        ));
    }
    let new_total = existing_total
        .checked_add(bytes.len())
        .ok_or_else(|| invalid("ledger byte total overflows"))?;
    if new_total > MAX_TOTAL_BYTES {
        return Err(invalid(
            "next ledger entry would exceed the total byte bound",
        ));
    }
    let sequence = entries.len() + 1;
    let name = format!("{sequence:08}.json");
    let new_head = sha256_hex(&bytes);
    publish(dir, &name, sequence, &bytes)?;
    Ok(new_head)
}

pub(super) fn append(
    path: &Path,
    expected: &str,
    build: impl FnOnce(&[Vec<u8>]) -> Result<Vec<u8>, GoalError>,
) -> Result<String, GoalError> {
    validate_expected(expected)?;
    let dir = match open_dir(path) {
        Ok(dir) => dir,
        Err(GoalError::NotFound(_)) if expected == EMPTY => return init::create(path, build),
        Err(error) => return Err(error),
    };
    let _lock = acquire_exclusive(&dir, path)?;
    append_locked(&dir, expected, build)
}

#[cfg(test)]
#[path = "journal/tests.rs"]
mod tests;
