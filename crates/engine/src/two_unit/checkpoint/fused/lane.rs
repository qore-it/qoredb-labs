//! Bounded append lane with two fixed witness copies for fused publication.

use std::fs::{self, DirBuilder, File};
use std::io;
use std::os::unix::fs::{DirBuilderExt, FileExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rustix::fs::{Mode, OFlags, open};
use rustix::io::Errno;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::super::{MAX_DELTA_BYTES, MAX_RECORDS, disk};
use crate::frame;
pub(super) use crate::two_unit::payload::{DATA_START, MAX_LANE_BYTES};
use crate::{Error, RecoveryMode, Result, StoreId, StoreInfo};

const LANE_FILE: &str = "commit.lane";
const LANE_VERSION: u64 = 1;
const PAGE: u64 = 4096;
const STAMP: usize = 1024;
const SLOTS: u64 = MAX_RECORDS + 1;
const IDENTITY_MAGIC: &[u8] = b"QFL1";
const WITNESS_MAGIC: &[u8] = b"QFW1";

pub(super) const MAX_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;
pub(super) const WITNESS_READ_BYTES: u64 = 2 * 9 * 1024;
const _: () = assert!(DATA_START == (1 + 2 * SLOTS) * PAGE);
const _: () = assert!(WITNESS_READ_BYTES == 2 * SLOTS * STAMP as u64);

pub(super) fn path(root: &Path) -> PathBuf {
    root.join(LANE_FILE)
}

/// Byte offset of one 1024-byte witness stamp for a decision range.
#[cfg(test)]
pub(super) fn witness_offset(first: u64, copy: usize) -> u64 {
    assert!(copy < 2, "lane has exactly two witness copies");
    slot_offset(first % SLOTS, copy)
}

fn slot_offset(slot: u64, copy: usize) -> u64 {
    PAGE + (copy as u64) * SLOTS * PAGE + slot * PAGE
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Identity {
    version: u64,
    store_id: StoreId,
    data_start: u64,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Publication<'a> {
    pub(super) first: u64,
    pub(super) offset: u64,
    pub(super) payload: &'a [u8],
    pub(super) deltas: [&'a [u8]; 2],
    pub(super) info: StoreInfo,
    pub(super) anchor: [u8; 32],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Witness {
    pub(super) first: u64,
    pub(super) offset: u64,
    pub(super) payload_bytes: u32,
    pub(super) deltas: [u32; 2],
    pub(super) info: StoreInfo,
    pub(super) anchor: [u8; 32],
    body_sha256: [u8; 32],
}

impl Witness {
    pub(super) fn count(&self) -> u64 {
        if self.deltas[1] == 0 { 1 } else { 2 }
    }

    pub(super) fn last(&self) -> u64 {
        self.first + (self.count() - 1)
    }

    pub(super) fn body_len(&self) -> u64 {
        u64::from(self.payload_bytes) + u64::from(self.deltas[0]) + u64::from(self.deltas[1])
    }

    pub(super) fn end(&self) -> u64 {
        self.offset + self.body_len()
    }

    fn validate(&self) -> Result<()> {
        if self.payload_bytes as usize > MAX_PAYLOAD_BYTES
            || self
                .deltas
                .iter()
                .any(|delta| *delta as usize > MAX_DELTA_BYTES)
        {
            return Err(Error::Limit("lane body exceeds its byte bound"));
        }
        if self.first == 0 || self.payload_bytes == 0 || self.deltas[0] == 0 {
            return Err(Error::Invalid(
                "lane publication requires a decision and payload",
            ));
        }
        if self.offset < DATA_START {
            return Err(Error::Corrupt("lane body overlaps the witness region"));
        }
        self.first
            .checked_add(self.count() - 1)
            .ok_or(Error::Limit("lane decision range overflows"))?;
        self.offset
            .checked_add(self.body_len())
            .filter(|end| *end <= MAX_LANE_BYTES)
            .ok_or(Error::Limit("lane body exceeds the lane bound"))?;
        Ok(())
    }
}

pub(super) struct Lane {
    id: StoreId,
    file: Arc<File>,
}

impl Lane {
    pub(super) fn create(root: &Path, id: StoreId) -> Result<Self> {
        ensure_root(root)?;
        let file = open_lane(&path(root), true)?;
        if file.metadata()?.len() == 0 {
            let identity = framed(
                IDENTITY_MAGIC,
                &frame::canonical(&Identity {
                    version: LANE_VERSION,
                    store_id: id,
                    data_start: DATA_START,
                })?,
                PAGE as usize,
            )?;
            let mut page = [0; PAGE as usize];
            page[..identity.len()].copy_from_slice(&identity);
            file.write_all_at(&page, 0)?;
            file.set_len(DATA_START)?;
        }
        let lane = Self::bind(file, id)?;
        lane.file.sync_all()?;
        disk::sync_dir(root)?;
        Ok(lane)
    }

    pub(super) fn open(root: &Path, id: StoreId) -> Result<Self> {
        if !fs::symlink_metadata(root)?.is_dir() {
            return Err(Error::Invalid("lane root must be a regular directory"));
        }
        Self::bind(open_lane(&path(root), false)?, id)
    }

    fn bind(file: File, id: StoreId) -> Result<Self> {
        let len = file.metadata()?.len();
        if !(DATA_START..=MAX_LANE_BYTES).contains(&len) {
            return Err(Error::Corrupt("lane length is outside its bound"));
        }
        read_identity(&file, id)?;
        Ok(Self {
            id,
            file: Arc::new(file),
        })
    }

    pub(super) fn file(&self) -> Arc<File> {
        Arc::clone(&self.file)
    }

    /// Current witnesses above `floor`, ascending by first decision.
    pub(super) fn active(&self, floor: u64) -> Result<Vec<Witness>> {
        let limit = floor.saturating_add(MAX_RECORDS);
        let mut active = Vec::new();
        for slot in 0..SLOTS {
            let mut valid = Vec::new();
            let mut invalid = false;
            for copy in 0..2usize {
                match self.classify(slot, copy)? {
                    Stamp::Absent => {}
                    Stamp::Invalid => invalid = true,
                    Stamp::Valid(witness) => valid.push(witness),
                }
            }
            let mut current: Vec<Witness> = valid
                .into_iter()
                .filter(|witness| witness.first > floor)
                .collect();
            if current.iter().any(|witness| witness.last() > limit) {
                return Err(Error::Corrupt("lane witness is beyond the replay window"));
            }
            match current.len() {
                0 if invalid => {
                    return Err(Error::Corrupt("lane witness copy is ambiguous"));
                }
                0 => {}
                1 => active.push(current.pop().expect("one witness")),
                _ => {
                    if current[0] != current[1] {
                        return Err(Error::Corrupt("lane witness copies disagree"));
                    }
                    active.push(current[0]);
                }
            }
        }
        active.sort_unstable_by_key(|witness| witness.first);
        Ok(active)
    }

    pub(super) fn read_body(&self, witness: &Witness) -> Result<Vec<u8>> {
        witness.validate()?;
        let len = usize::try_from(witness.body_len())
            .map_err(|_| Error::Limit("lane body exceeds addressable memory"))?;
        let mut body = vec![0; len];
        read_at(&self.file, &mut body, witness.offset)?;
        if Sha256::digest(&body).as_slice() != witness.body_sha256.as_slice() {
            return Err(Error::Corrupt("lane body digest mismatch"));
        }
        Ok(body)
    }

    pub(super) fn publish(&self, floor: u64, publication: Publication<'_>) -> Result<Witness> {
        #[cfg(test)]
        let _publication = crate::ack_trace::Span::new(crate::ack_trace::Phase::FusedPublication);
        let pair = !publication.deltas[1].is_empty();
        let witness = Witness {
            first: publication.first,
            offset: publication.offset,
            payload_bytes: u32::try_from(publication.payload.len())
                .map_err(|_| Error::Limit("lane payload exceeds its bound"))?,
            deltas: [
                u32::try_from(publication.deltas[0].len())
                    .map_err(|_| Error::Limit("lane delta exceeds its bound"))?,
                u32::try_from(publication.deltas[1].len())
                    .map_err(|_| Error::Limit("lane delta exceeds its bound"))?,
            ],
            info: publication.info,
            anchor: publication.anchor,
            body_sha256: digest(publication.payload, publication.deltas, pair),
        };
        witness.validate()?;
        self.reserve(floor, &witness)?;
        let stamp = encode_stamp(&witness)?;

        let split = publication.payload.len() / 2;
        let mut cursor = publication.offset;
        self.write_body(cursor, &publication.payload[..split])?;
        cursor += split as u64;
        #[cfg(test)]
        super::reach(super::FusedCrash::DuringBody);
        self.write_body(cursor, &publication.payload[split..])?;
        cursor += (publication.payload.len() - split) as u64;
        self.write_body(cursor, publication.deltas[0])?;
        cursor += publication.deltas[0].len() as u64;
        if pair {
            self.write_body(cursor, publication.deltas[1])?;
            cursor += publication.deltas[1].len() as u64;
        }
        debug_assert_eq!(cursor, witness.end());
        #[cfg(test)]
        super::reach(super::FusedCrash::BeforeWitness);

        let slot = witness.first % SLOTS;
        let published = (|| -> Result<()> {
            self.write_body(slot_offset(slot, 0), &stamp)?;
            #[cfg(test)]
            super::reach(super::FusedCrash::AfterFirstWitness);
            self.write_body(slot_offset(slot, 1), &stamp)?;
            self.sync()
        })();
        if let Err(error) = published {
            // A failed witness write may still have published one copy.
            return Err(Error::OutcomeUnknown(format!(
                "lane witness publication failed: {error}"
            )));
        }
        Ok(witness)
    }

    /// Rewrites deficient witness copies after an exclusive reopen, then syncs.
    ///
    /// Returns the stamp bytes reread, for open work accounting.
    pub(super) fn stabilize(&self, witnesses: &[Witness]) -> Result<u64> {
        let mut read_bytes = 0;
        for witness in witnesses {
            witness.validate()?;
            let slot = witness.first % SLOTS;
            let stamp = encode_stamp(witness)?;
            let mut matched = [false; 2];
            for (copy, matched) in matched.iter_mut().enumerate() {
                let mut bytes = [0; STAMP];
                read_at(&self.file, &mut bytes, slot_offset(slot, copy))?;
                read_bytes += STAMP as u64;
                if let Stamp::Valid(other) = classify_stamp(&bytes, self.id, slot)
                    && other != *witness
                    && other.first >= witness.first
                {
                    return Err(Error::Corrupt(
                        "lane witness copy conflicts with the recovered witness",
                    ));
                }
                *matched = bytes == stamp;
            }
            if !matched.contains(&true) {
                return Err(Error::Corrupt("lane witness is not durable in either copy"));
            }
            for (copy, matched) in matched.into_iter().enumerate() {
                if !matched {
                    self.write_body(slot_offset(slot, copy), &stamp)?;
                }
            }
        }
        self.file.sync_all()?;
        Ok(read_bytes)
    }

    fn classify(&self, slot: u64, copy: usize) -> Result<Stamp> {
        let mut bytes = [0; STAMP];
        read_at(&self.file, &mut bytes, slot_offset(slot, copy))?;
        Ok(classify_stamp(&bytes, self.id, slot))
    }

    fn write_body(&self, offset: u64, bytes: &[u8]) -> Result<()> {
        if !bytes.is_empty() {
            self.file.write_all_at(bytes, offset)?;
        }
        Ok(())
    }

    fn sync(&self) -> Result<()> {
        #[cfg(test)]
        let _span = crate::ack_trace::Span::new(crate::ack_trace::Phase::FusedFileSync);
        self.file.sync_all()?;
        #[cfg(test)]
        super::reach(super::FusedCrash::AfterSync);
        Ok(())
    }

    /// Rejects a publication that would reuse a required slot or published bytes.
    fn reserve(&self, floor: u64, witness: &Witness) -> Result<()> {
        let limit = floor.saturating_add(MAX_RECORDS);
        if witness.info.store_id != self.id
            || witness.info.recovery_mode != RecoveryMode::AllocatorSnapshot
        {
            return Err(Error::Invalid("lane publication has a foreign identity"));
        }
        if witness.first <= floor || witness.last() > limit {
            return Err(Error::Invalid(
                "lane publication is outside the replay window",
            ));
        }
        let active = self.active(floor)?;
        if active
            .iter()
            .any(|current| current.first % SLOTS == witness.first % SLOTS)
        {
            return Err(Error::Invalid("lane witness slot is still required"));
        }
        if active.iter().any(|current| witness.offset < current.end()) {
            return Err(Error::Invalid("lane body would overwrite published bytes"));
        }
        Ok(())
    }
}

enum Stamp {
    Absent,
    Invalid,
    Valid(Witness),
}

fn classify_stamp(bytes: &[u8; STAMP], id: StoreId, slot: u64) -> Stamp {
    if bytes.iter().all(|byte| *byte == 0) {
        return Stamp::Absent;
    }
    let witness = record(bytes, WITNESS_MAGIC)
        .and_then(|record| disk::checked(record, WITNESS_MAGIC).ok())
        .and_then(|signed| signed.get(4..))
        .and_then(|json| serde_json::from_slice::<Witness>(json).ok())
        .filter(|witness| {
            witness.info.store_id == id
                && witness.info.recovery_mode == RecoveryMode::AllocatorSnapshot
                && witness.first % SLOTS == slot
                && witness.validate().is_ok()
        });
    witness.map_or(Stamp::Invalid, Stamp::Valid)
}

fn digest(payload: &[u8], deltas: [&[u8]; 2], pair: bool) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(payload);
    hasher.update(deltas[0]);
    if pair {
        hasher.update(deltas[1]);
    }
    hasher.finalize().into()
}

fn encode_stamp(witness: &Witness) -> Result<[u8; STAMP]> {
    let bytes = framed(WITNESS_MAGIC, &frame::canonical(witness)?, STAMP)?;
    let mut stamp = [0; STAMP];
    stamp[..bytes.len()].copy_from_slice(&bytes);
    Ok(stamp)
}

/// Length-prefixed, signed record for a zero-padded fixed region.
fn framed(magic: &[u8], json: &[u8], cap: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(json.len() + 8 + 32);
    bytes.extend_from_slice(magic);
    bytes.extend_from_slice(&(json.len() as u32).to_le_bytes());
    bytes.extend_from_slice(json);
    disk::sign(&mut bytes, cap)?;
    Ok(bytes)
}

fn read_identity(file: &File, id: StoreId) -> Result<()> {
    let mut page = [0; PAGE as usize];
    read_at(file, &mut page, 0)?;
    let record = record(&page, IDENTITY_MAGIC).ok_or(Error::Corrupt("unknown lane identity"))?;
    let signature = disk::checked(record, IDENTITY_MAGIC)?;
    let json = signature
        .get(4..)
        .ok_or(Error::Corrupt("truncated lane identity record"))?;
    let identity: Identity =
        serde_json::from_slice(json).map_err(|_| Error::Corrupt("invalid lane identity JSON"))?;
    if identity.version != LANE_VERSION || identity.data_start != DATA_START {
        return Err(Error::Corrupt("lane identity layout mismatch"));
    }
    if identity.store_id != id {
        return Err(Error::Corrupt("lane belongs to another store"));
    }
    Ok(())
}

/// Signed record inside a padded fixed region, or `None` when it is invalid.
fn record<'a>(bytes: &'a [u8], magic: &[u8]) -> Option<&'a [u8]> {
    if !bytes.starts_with(magic) {
        return None;
    }
    let head = magic.len() + 4;
    let len = u32::from_le_bytes(bytes.get(magic.len()..head)?.try_into().ok()?) as usize;
    let end = head.checked_add(len)?.checked_add(32)?;
    if end > bytes.len() || bytes[end..].iter().any(|byte| *byte != 0) {
        return None;
    }
    Some(&bytes[..end])
}

fn read_at(file: &File, buffer: &mut [u8], offset: u64) -> Result<()> {
    match file.read_exact_at(buffer, offset) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
            Err(Error::Corrupt("lane region is truncated"))
        }
        Err(error) => Err(error.into()),
    }
}

fn ensure_root(root: &Path) -> Result<()> {
    match fs::symlink_metadata(root) {
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => Err(Error::Invalid("lane root must be a regular directory")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            DirBuilder::new().mode(0o700).create(root)?;
            Ok(())
        }
        Err(error) => Err(error.into()),
    }
}

fn open_lane(path: &Path, create: bool) -> Result<File> {
    let mut flags = OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    if create {
        flags |= OFlags::CREATE;
    }
    let file = File::from(open(path, flags, Mode::RUSR | Mode::WUSR).map_err(
        |error| match error {
            Errno::NOENT | Errno::LOOP if !create => {
                Error::Corrupt("required lane is missing or not regular")
            }
            _ => Error::Io(error.into()),
        },
    )?);
    if !file.metadata()?.is_file() {
        return Err(Error::Corrupt("lane path is not a regular file"));
    }
    Ok(file)
}

#[cfg(test)]
mod tests;
