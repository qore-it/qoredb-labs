//! Fused lane payload slices for the checkpoint publication prototype.

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::Arc;

use super::slots::Slots;
use super::{Extents, encode_pieces};
use crate::frame::CompressionPolicy;
use crate::{Error, Result, Transaction};

const PAGE_BYTES: u64 = 4096;
const WITNESS_SLOTS: u64 = 9;
const WITNESS_COPIES: u64 = 2;

/// First byte of the append region: one identity page, then two witness regions.
pub(crate) const DATA_START: u64 = (1 + WITNESS_COPIES * WITNESS_SLOTS) * PAGE_BYTES;
/// Fixed byte bound of the experimental lane.
pub(crate) const MAX_LANE_BYTES: u64 = 256 * 1024 * 1024;

pub(crate) fn valid_range(offset: u64, len: u64) -> bool {
    offset >= DATA_START
        && len != 0
        && offset
            .checked_add(len)
            .is_some_and(|end| end <= MAX_LANE_BYTES)
}

impl Extents {
    /// Opens the legacy slots and pins the lane that fused payload slices address.
    pub(crate) fn open_fused(root: &Path, lane: Arc<File>) -> Result<Self> {
        Ok(Self::with_slots(Slots::open(root)?, Some(lane)))
    }

    /// Encodes the unit fragments, asks `stage` to place each in the lane, and
    /// records the returned absolute offsets in the new locator.
    pub(crate) fn stage_in_lane(
        &self,
        transaction: &Transaction,
        policy: &dyn CompressionPolicy,
        mut stage: impl FnMut(&[u8]) -> Result<u64>,
    ) -> Result<(Vec<u8>, u64)> {
        let (locator, stored_bytes) = encode_pieces(transaction, policy, |_unit, bytes| {
            let offset = stage(bytes)?;
            if !valid_range(offset, bytes.len() as u64) {
                return Err(Error::Limit(
                    "fused payload offset is outside the lane append region",
                ));
            }
            Ok(Some(offset))
        })?;
        Ok((locator.serialize()?, stored_bytes))
    }
}

pub(super) fn read(lane: Option<&File>, offset: u64, len: usize) -> Result<Vec<u8>> {
    let lane = lane.ok_or(Error::Corrupt("fused locator requires a pinned lane"))?;
    let length = len as u64;
    if !valid_range(offset, length) {
        return Err(Error::Corrupt(
            "fused payload range is outside the lane append region",
        ));
    }
    let total = lane
        .metadata()
        .map_err(|_| Error::Corrupt("fused lane metadata is unavailable"))?
        .len();
    if !offset.checked_add(length).is_some_and(|end| end <= total) {
        return Err(Error::Corrupt("short fused payload"));
    }
    let mut bytes = vec![0; len];
    lane.read_exact_at(&mut bytes, offset)
        .map_err(|error| match error.kind() {
            io::ErrorKind::UnexpectedEof => Error::Corrupt("short fused payload"),
            _ => Error::Storage(format!("cannot read fused payload: {error}")),
        })?;
    Ok(bytes)
}

#[cfg(test)]
#[test]
fn slice_read_requires_the_lane_and_the_exact_bounded_range() {
    let tmp = tempfile::tempdir().unwrap();
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(tmp.path().join("lane"))
        .unwrap();
    file.write_all_at(b"prefix:middle:suffix", DATA_START)
        .unwrap();
    assert_eq!(read(Some(&file), DATA_START + 7, 6).unwrap(), b"middle");
    for (lane, offset, bytes) in [
        (None, DATA_START, 1),
        (Some(&file), DATA_START - 1, 1),
        (Some(&file), DATA_START, 0),
        (Some(&file), DATA_START, 21),
        (Some(&file), MAX_LANE_BYTES, 1),
        (Some(&file), u64::MAX, 2),
    ] {
        assert!(matches!(read(lane, offset, bytes), Err(Error::Corrupt(_))));
    }
}
