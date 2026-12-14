use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use redb::StorageBackend;
use rustix::fs::{Mode, OFlags, open};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::image::{Change, Image};
use super::redo;
use super::{JournalEncoding, MAX_IMAGE_BYTES, MAX_RECORDS};
use crate::{Error, RecoveryMode, Result, StoreInfo};

mod bundle;

pub(super) const GENESIS: [u8; 32] = [0; 32];
const STATE_MAGIC: &[u8] = b"QCS1";
const STATE_CAP: usize = 8192;
const HEADER_BYTES: u64 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Checkpoint {
    pub generation: u64,
    pub through: u64,
    pub anchor: [u8; 32],
    pub len: u64,
    pub(super) header_sha256: [u8; 32],
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct State {
    pub info: StoreInfo,
    pub tip: u64,
    pub anchor: [u8; 32],
    pub newest: Checkpoint,
    pub older: Option<Checkpoint>,
}

impl State {
    pub fn floor(self) -> Checkpoint {
        self.older.unwrap_or(self.newest)
    }

    pub(super) fn validate(self) -> Result<()> {
        if self.info.recovery_mode != RecoveryMode::AllocatorSnapshot
            || self.info.events < self.info.head
            || self.tip < self.newest.through
            || self
                .tip
                .checked_sub(self.floor().through)
                .is_none_or(|n| n > MAX_RECORDS)
            || match self.older {
                None => self.newest.generation != 0 || self.newest.through != 0,
                Some(old) => {
                    old.generation >= self.newest.generation || old.through > self.newest.through
                }
            }
            || [Some(self.newest), self.older]
                .into_iter()
                .flatten()
                .any(|root| {
                    !(HEADER_BYTES..=MAX_IMAGE_BYTES).contains(&root.len)
                        || (root.through == 0 && root.anchor != GENESIS)
                        || (root.through == self.tip && root.anchor != self.anchor)
                })
        {
            return Err(Error::Corrupt("invalid checkpoint root state"));
        }
        Ok(())
    }
}

pub(super) fn checkpoint_path(root: &Path, generation: u64) -> PathBuf {
    root.join(format!("checkpoint-{generation:020}.qdb"))
}

pub(super) fn delta_path(root: &Path, index: u64) -> PathBuf {
    root.join(format!("delta-{index:020}.bin"))
}

pub(super) struct Owner {
    file: File,
    pid: u32,
}

impl Drop for Owner {
    fn drop(&mut self) {
        // A concurrent spawn may hold a duplicate until exec.
        if self.pid == std::process::id() {
            let _ = self.file.unlock();
        }
    }
}

pub(super) fn lock(root: &Path) -> Result<Owner> {
    if !fs::symlink_metadata(root)?.is_dir() {
        return Err(Error::Invalid(
            "checkpoint root must be a regular directory",
        ));
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("owner.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Owner {
            file,
            pid: std::process::id(),
        }),
        Err(TryLockError::WouldBlock) => Err(Error::Storage("checkpoint root is locked".into())),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

#[test]
fn owner_release_does_not_wait_for_an_inherited_descriptor() {
    let dir = tempfile::tempdir().unwrap();
    let owner = lock(dir.path()).unwrap();
    let inherited = owner.file.try_clone().unwrap();
    let foreign = Owner {
        file: inherited.try_clone().unwrap(),
        pid: owner.pid.wrapping_add(1),
    };
    drop(foreign);
    assert!(matches!(lock(dir.path()), Err(Error::Storage(_))));
    drop(owner);
    let successor = lock(dir.path()).expect("reopen while a duplicate descriptor exists");
    drop(inherited);
    assert!(matches!(lock(dir.path()), Err(Error::Storage(_))));
    drop(successor);
    assert!(lock(dir.path()).is_ok());
}

pub(super) fn read_state(root: &Path) -> Result<State> {
    let bytes = read_bounded(&root.join("root.state"), STATE_CAP)?;
    let body = checked(&bytes, STATE_MAGIC)?;
    let state: State =
        serde_json::from_slice(body).map_err(|_| Error::Corrupt("invalid checkpoint root JSON"))?;
    state.validate()?;
    Ok(state)
}

pub(super) fn write_state(root: &Path, state: State) -> Result<()> {
    #[cfg(test)]
    let _root = crate::ack_trace::Span::new(crate::ack_trace::Phase::Root);
    state.validate()?;
    let mut bytes = STATE_MAGIC.to_vec();
    bytes.extend_from_slice(&crate::frame::canonical(&state)?);
    sign(&mut bytes, STATE_CAP)?;
    replace_root_state(root, "root.state", "root.pending", &bytes)
}

pub(super) fn replace_root_state(
    root: &Path,
    name: &str,
    pending: &str,
    bytes: &[u8],
) -> Result<()> {
    let tmp = root.join(pending);
    let file = stage_fresh(&tmp, bytes)?;
    {
        #[cfg(test)]
        let _span = crate::ack_trace::Span::new(crate::ack_trace::Phase::RootFileSync);
        file.sync_all()?;
    }
    drop(file);
    fs::rename(tmp, root.join(name))?;
    let dir = File::open(root)?;
    #[cfg(test)]
    let _span = crate::ack_trace::Span::new(crate::ack_trace::Phase::RootDirSync);
    dir.sync_all()?;
    Ok(())
}

pub(super) fn make_initial(root: &Path, catalog: &Path) -> Result<Checkpoint> {
    let path = checkpoint_path(root, 0);
    fs::rename(catalog, &path)?;
    sync_dir(catalog.parent().expect("catalog parent"))?;
    sync_dir(root)?;
    let file = regular_file(&path)?;
    describe(&file, 0, 0, GENESIS)
}

pub(super) fn write_checkpoint(
    root: &Path,
    generation: u64,
    tip: u64,
    anchor: [u8; 32],
    image: &Image,
) -> Result<Checkpoint> {
    let path = checkpoint_path(root, generation);
    let mut file = fresh_file(&path)?;
    let len = image.len()?;
    let mut buffer = vec![0; 64 * 1024];
    let mut offset = 0;
    while offset < len {
        let chunk = (len - offset).min(buffer.len() as u64) as usize;
        image.read(offset, &mut buffer[..chunk])?;
        file.write_all(&buffer[..chunk])?;
        offset += chunk as u64;
    }
    file.sync_all()?;
    sync_dir(root)?;
    describe(&file, generation, tip, anchor)
}

fn describe(file: &File, generation: u64, through: u64, anchor: [u8; 32]) -> Result<Checkpoint> {
    let len = file.metadata()?.len();
    if !(HEADER_BYTES..=MAX_IMAGE_BYTES).contains(&len) {
        return Err(Error::Limit(
            "checkpoint image is outside the prototype bound",
        ));
    }
    Ok(Checkpoint {
        generation,
        through,
        anchor,
        len,
        header_sha256: header_hash(file)?,
    })
}

pub(super) fn open_checkpoint(
    root: &Path,
    check: Checkpoint,
    header_reads: &mut u64,
) -> Result<Option<File>> {
    let path = checkpoint_path(root, check.generation);
    let file = match regular_file(&path) {
        Err(Error::Io(e)) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(Error::Corrupt(_)) => return Ok(None),
        other => other?,
    };
    if file.metadata()?.len() != check.len {
        return Ok(None);
    }
    let hash = header_hash(&file)?;
    *header_reads += HEADER_BYTES;
    Ok((hash == check.header_sha256).then_some(file))
}

fn header_hash(file: &File) -> Result<[u8; 32]> {
    let mut bytes = [0; HEADER_BYTES as usize];
    file.read_exact_at(&mut bytes, 0)?;
    Ok(Sha256::digest(bytes).into())
}

pub(super) fn encode_delta(
    index: u64,
    previous: [u8; 32],
    changes: Vec<Change>,
    encoding: JournalEncoding,
) -> Result<redo::Encoded> {
    #[cfg(test)]
    let _span = crate::ack_trace::Span::new(crate::ack_trace::Phase::RedoEncoding);
    let raw = redo::encode(index, previous, &changes)?;
    match encoding {
        JournalEncoding::Raw => Ok(raw),
        JournalEncoding::Lossless => redo::lossless(raw),
    }
}

pub(super) fn persist_delta(root: &Path, index: u64, record: &redo::Encoded) -> Result<()> {
    #[cfg(test)]
    let _journal = crate::ack_trace::Span::new(crate::ack_trace::Phase::Journal);
    let file = stage_fresh(&delta_path(root, index), &record.bytes)?;
    {
        #[cfg(test)]
        let _span = crate::ack_trace::Span::new(crate::ack_trace::Phase::JournalFileSync);
        file.sync_all()?;
    }
    drop(file);
    let dir = File::open(root)?;
    {
        #[cfg(test)]
        let _span = crate::ack_trace::Span::new(crate::ack_trace::Phase::JournalDirSync);
        dir.sync_all()?;
    }
    Ok(())
}

pub(super) fn persist_bundle(
    root: &Path,
    index: u64,
    first: &redo::Encoded,
    second: &redo::Encoded,
) -> Result<()> {
    bundle::write(root, index, &first.bytes, &second.bytes)
}

#[cfg(test)]
pub(super) const BUNDLE_HEADER_BYTES: u64 = bundle::HEADER_BYTES;

#[cfg(test)]
pub(super) fn bundle_replay_sizes(root: &Path, first: u64) -> Result<[u64; 2]> {
    bundle::replay_sizes(root, first)
}

pub(super) fn replay_delta(
    root: &Path,
    index: u64,
    previous: [u8; 32],
    image: &Image,
) -> Result<([u8; 32], u64)> {
    let file = match regular_file(&delta_path(root, index)) {
        Err(Error::Io(e)) if e.kind() == io::ErrorKind::NotFound => {
            return Err(Error::Corrupt("required catalog delta is missing"));
        }
        result => result?,
    };
    let (bytes, read_bytes) = bundle::read_record(file, index)?;
    let hash = redo::decode(&bytes, index, previous, |change| {
        image
            .apply(&change)
            .map_err(|_| Error::Corrupt("catalog delta cannot be applied within image bounds"))
    })?;
    Ok((hash, read_bytes))
}

pub(super) fn sign(bytes: &mut Vec<u8>, cap: usize) -> Result<[u8; 32]> {
    if bytes.len().saturating_add(32) > cap {
        return Err(Error::Limit("checkpoint record exceeds its byte bound"));
    }
    let hash: [u8; 32] = Sha256::digest(bytes.as_slice()).into();
    bytes.extend_from_slice(&hash);
    Ok(hash)
}

pub(super) fn checked<'a>(bytes: &'a [u8], magic: &[u8]) -> Result<&'a [u8]> {
    if bytes.len() < magic.len() + 32 || !bytes.starts_with(magic) {
        return Err(Error::Corrupt("unknown or truncated checkpoint record"));
    }
    let (body, hash) = bytes.split_at(bytes.len() - 32);
    if Sha256::digest(body).as_slice() != hash {
        return Err(Error::Corrupt("checkpoint record digest mismatch"));
    }
    Ok(&body[magic.len()..])
}

pub(super) fn regular_file(path: &Path) -> Result<File> {
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let file = File::from(open(path, flags, Mode::empty()).map_err(io::Error::from)?);
    if !file.metadata()?.is_file() {
        return Err(Error::Corrupt("checkpoint path is not a regular file"));
    }
    Ok(file)
}

pub(super) fn read_bounded(path: &Path, cap: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    regular_file(path)?
        .take(cap as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > cap {
        return Err(Error::Corrupt("checkpoint record exceeds read bound"));
    }
    Ok(bytes)
}

pub(super) fn fresh_file(path: &Path) -> io::Result<File> {
    // Only an unpublished slot may be replaced.
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(path)
}

fn stage_fresh(path: &Path, bytes: &[u8]) -> Result<File> {
    let mut file = fresh_file(path)?;
    file.write_all(bytes)?;
    Ok(file)
}

pub(super) fn sync_dir(path: &Path) -> Result<()> {
    File::open(path)?.sync_all()?;
    Ok(())
}

pub(super) fn prune(root: &Path, before: State, after: State) -> Result<()> {
    for index in before.floor().through..after.floor().through {
        remove_if_exists(&delta_path(root, index + 1))?;
    }
    prune_checkpoints(root, before, after)
}

pub(super) fn prune_checkpoints(root: &Path, before: State, after: State) -> Result<()> {
    for old in [before.older, Some(before.newest)].into_iter().flatten() {
        if old != after.floor() && old != after.newest {
            remove_if_exists(&checkpoint_path(root, old.generation))?;
        }
    }
    sync_dir(root)
}

fn remove_if_exists(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::two_unit::checkpoint::MAX_DELTA_BYTES;

    #[test]
    fn refuses_a_checkpoint_beyond_the_tip() {
        let valid = Checkpoint {
            generation: 1,
            through: 2,
            anchor: [7; 32],
            len: HEADER_BYTES,
            header_sha256: [8; 32],
        };
        let state = State {
            info: StoreInfo {
                store_id: crate::StoreId([9; 16]),
                head: 2,
                events: 2,
                logical_payload_bytes: 2,
                stored_frame_bytes: 1024,
                recovery_mode: RecoveryMode::AllocatorSnapshot,
            },
            tip: 2,
            anchor: valid.anchor,
            newest: valid,
            older: Some(Checkpoint {
                generation: 0,
                through: 3,
                ..valid
            }),
        };
        assert!(matches!(state.validate(), Err(Error::Corrupt(_))));
    }

    #[test]
    fn oversized_delta_is_not_written() {
        let root = tempfile::tempdir().unwrap();
        let changes = vec![Change::Write {
            offset: 0,
            bytes: vec![0; MAX_DELTA_BYTES],
        }];
        let result = encode_delta(1, GENESIS, changes, JournalEncoding::Lossless)
            .and_then(|record| persist_delta(root.path(), 1, &record));
        assert!(matches!(result, Err(Error::Limit(_))));
        assert!(!delta_path(root.path(), 1).exists());
    }
}
