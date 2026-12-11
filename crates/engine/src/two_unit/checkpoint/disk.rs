use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use redb::StorageBackend;
use rustix::fs::{Mode, OFlags, open};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::image::{Change, Image};
use super::{MAX_DELTA_BYTES, MAX_IMAGE_BYTES, MAX_RECORDS};
use crate::{Error, RecoveryMode, Result, StoreInfo};

pub(super) const GENESIS: [u8; 32] = [0; 32];
const STATE_MAGIC: &[u8] = b"QCS1";
const DELTA_MAGIC: &[u8] = b"QCD1";
const STATE_CAP: usize = 8192;
const HEADER_BYTES: u64 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Checkpoint {
    pub generation: u64,
    pub through: u64,
    pub anchor: [u8; 32],
    pub len: u64,
    header_sha256: [u8; 32],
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

    fn validate(self) -> Result<()> {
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

pub(super) fn lock(root: &Path) -> Result<File> {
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
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(Error::Storage("checkpoint root is locked".into())),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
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
    state.validate()?;
    let mut bytes = STATE_MAGIC.to_vec();
    bytes.extend_from_slice(&crate::frame::canonical(&state)?);
    sign(&mut bytes, STATE_CAP)?;
    let tmp = root.join("root.pending");
    write_fresh(&tmp, &bytes)?;
    fs::rename(tmp, root.join("root.state"))?;
    sync_dir(root)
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

pub(super) fn write_delta(
    root: &Path,
    index: u64,
    previous: [u8; 32],
    changes: Vec<Change>,
) -> Result<[u8; 32]> {
    if changes.is_empty() {
        return Err(Error::Corrupt("decision produced no catalog delta"));
    }
    let mut bytes = DELTA_MAGIC.to_vec();
    bytes.extend_from_slice(&index.to_be_bytes());
    bytes.extend_from_slice(&previous);
    for change in changes {
        match change {
            Change::Resize(len) => {
                if bytes.len() + 9 + 32 > MAX_DELTA_BYTES {
                    return Err(Error::Limit("catalog delta exceeds the replay byte bound"));
                }
                bytes.push(0);
                bytes.extend_from_slice(&len.to_be_bytes());
            }
            Change::Write {
                offset,
                bytes: data,
            } => {
                let len = u32::try_from(data.len())
                    .map_err(|_| Error::Limit("catalog delta write is too large"))?;
                if bytes.len() + 13 + data.len() + 32 > MAX_DELTA_BYTES {
                    return Err(Error::Limit("catalog delta exceeds the replay byte bound"));
                }
                bytes.push(1);
                bytes.extend_from_slice(&offset.to_be_bytes());
                bytes.extend_from_slice(&len.to_be_bytes());
                bytes.extend_from_slice(&data);
            }
        }
    }
    let hash = sign(&mut bytes, MAX_DELTA_BYTES)?;
    write_fresh(&delta_path(root, index), &bytes)?;
    sync_dir(root)?;
    Ok(hash)
}

pub(super) fn replay_delta(
    root: &Path,
    index: u64,
    previous: [u8; 32],
    image: &Image,
) -> Result<([u8; 32], u64)> {
    let bytes = match read_bounded(&delta_path(root, index), MAX_DELTA_BYTES) {
        Err(Error::Io(e)) if e.kind() == io::ErrorKind::NotFound => {
            return Err(Error::Corrupt("required catalog delta is missing"));
        }
        result => result?,
    };
    let mut body = checked(&bytes, DELTA_MAGIC)?;
    if number(&mut body)? != index || take(&mut body, 32)? != previous || body.is_empty() {
        return Err(Error::Corrupt(
            "catalog delta does not continue the acknowledged chain",
        ));
    }
    while !body.is_empty() {
        let change = match take(&mut body, 1)?[0] {
            0 => Change::Resize(number(&mut body)?),
            1 => {
                let offset = number(&mut body)?;
                let len = u32::from_be_bytes(take(&mut body, 4)?.try_into().expect("four bytes"));
                Change::Write {
                    offset,
                    bytes: take(&mut body, len as usize)?.to_vec(),
                }
            }
            _ => return Err(Error::Corrupt("unknown catalog delta operation")),
        };
        image
            .apply(&change)
            .map_err(|_| Error::Corrupt("catalog delta cannot be applied within image bounds"))?;
    }
    let hash = bytes[bytes.len() - 32..]
        .try_into()
        .expect("verified digest");
    Ok((hash, bytes.len() as u64))
}

fn number(bytes: &mut &[u8]) -> Result<u64> {
    Ok(u64::from_be_bytes(
        take(bytes, 8)?.try_into().expect("eight bytes"),
    ))
}

fn take<'a>(bytes: &mut &'a [u8], len: usize) -> Result<&'a [u8]> {
    let (field, rest) = bytes
        .split_at_checked(len)
        .ok_or(Error::Corrupt("truncated catalog delta"))?;
    *bytes = rest;
    Ok(field)
}

fn sign(bytes: &mut Vec<u8>, cap: usize) -> Result<[u8; 32]> {
    if bytes.len().saturating_add(32) > cap {
        return Err(Error::Limit("checkpoint record exceeds its byte bound"));
    }
    let hash: [u8; 32] = Sha256::digest(bytes.as_slice()).into();
    bytes.extend_from_slice(&hash);
    Ok(hash)
}

fn checked<'a>(bytes: &'a [u8], magic: &[u8]) -> Result<&'a [u8]> {
    if bytes.len() < magic.len() + 32 || !bytes.starts_with(magic) {
        return Err(Error::Corrupt("unknown or truncated checkpoint record"));
    }
    let (body, hash) = bytes.split_at(bytes.len() - 32);
    if Sha256::digest(body).as_slice() != hash {
        return Err(Error::Corrupt("checkpoint record digest mismatch"));
    }
    Ok(&body[magic.len()..])
}

fn regular_file(path: &Path) -> Result<File> {
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let file = File::from(open(path, flags, Mode::empty()).map_err(io::Error::from)?);
    if !file.metadata()?.is_file() {
        return Err(Error::Corrupt("checkpoint path is not a regular file"));
    }
    Ok(file)
}

fn read_bounded(path: &Path, cap: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    regular_file(path)?
        .take(cap as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > cap {
        return Err(Error::Corrupt("checkpoint record exceeds read bound"));
    }
    Ok(bytes)
}

fn fresh_file(path: &Path) -> io::Result<File> {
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

fn write_fresh(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = fresh_file(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

pub(super) fn sync_dir(path: &Path) -> Result<()> {
    File::open(path)?.sync_all()?;
    Ok(())
}

pub(super) fn prune(root: &Path, before: State, after: State) -> Result<()> {
    for index in before.floor().through..after.floor().through {
        remove_if_exists(&delta_path(root, index + 1))?;
    }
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
        assert!(matches!(
            write_delta(root.path(), 1, GENESIS, changes),
            Err(Error::Limit(_))
        ));
        assert!(!delta_path(root.path(), 1).exists());
    }
}
