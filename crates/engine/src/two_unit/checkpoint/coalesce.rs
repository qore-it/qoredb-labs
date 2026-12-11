//! Coalesces one decision's ordered changes into its final surviving ranges.
//!
//! The result replays byte-for-byte over the same sealed base image without
//! reading it. Writes overwritten by later writes or discarded by a later
//! shrink are dropped, the smallest explicit length is materialized first, and
//! the final length is restored after the surviving writes.

use std::collections::BTreeMap;

use crate::{Error, Result};

use super::MAX_IMAGE_BYTES;
use super::image::Change;

pub(super) fn coalesce(changes: &[Change]) -> Result<Vec<Change>> {
    let mut written = Written::default();
    let mut smallest_resize: Option<u64> = None;
    let mut final_len: Option<u64> = None;

    for change in changes {
        match change {
            Change::Resize(len) => {
                if *len > MAX_IMAGE_BYTES {
                    return Err(Error::Invalid(
                        "coalesced resize exceeds the checkpoint image limit",
                    ));
                }
                smallest_resize = Some(smallest_resize.map_or(*len, |min| min.min(*len)));
                written.truncate(*len);
                final_len = Some(*len);
            }
            Change::Write { offset, bytes } => {
                // The image view treats an empty write as a no-op.
                if bytes.is_empty() {
                    continue;
                }
                let end = write_end(*offset, bytes)?;
                written.put(*offset, bytes);
                if let Some(len) = final_len {
                    final_len = Some(len.max(end));
                }
            }
        }
    }

    let mut out = Vec::with_capacity(written.segments.len() + 2);
    let mut length = 0;
    if let Some(min) = smallest_resize {
        out.push(Change::Resize(min));
        length = min;
    }
    for (offset, bytes) in written.segments {
        length = length.max(offset + bytes.len() as u64);
        out.push(Change::Write { offset, bytes });
    }
    if let Some(final_len) = final_len {
        if final_len < length {
            return Err(Error::Invalid(
                "coalesced writes extend past the final image length",
            ));
        }
        if final_len > length {
            out.push(Change::Resize(final_len));
        }
    }
    Ok(out)
}

fn write_end(offset: u64, bytes: &[u8]) -> Result<u64> {
    let len = u64::try_from(bytes.len())
        .map_err(|_| Error::Invalid("coalesced write length overflows"))?;
    let end = offset
        .checked_add(len)
        .ok_or(Error::Invalid("coalesced write offset overflows"))?;
    if end > MAX_IMAGE_BYTES {
        return Err(Error::Invalid(
            "coalesced write exceeds the checkpoint image limit",
        ));
    }
    Ok(end)
}

/// Last-write-wins set of surviving bytes as sorted, disjoint, non-adjacent
/// start-offset segments.
#[derive(Default)]
struct Written {
    segments: BTreeMap<u64, Vec<u8>>,
}

impl Written {
    /// Discards everything at or above `len`, mirroring an image shrink.
    fn truncate(&mut self, len: u64) {
        let starts: Vec<u64> = self
            .segments
            .range(len..)
            .map(|(&start, _)| start)
            .collect();
        for start in starts {
            self.segments.remove(&start);
        }
        if let Some((&start, bytes)) = self.segments.range_mut(..len).next_back() {
            let keep = (len - start) as usize;
            if keep < bytes.len() {
                bytes.truncate(keep);
            }
        }
    }

    /// Overwrites `[start, start + data.len())` and merges adjacent segments.
    fn put(&mut self, start: u64, data: &[u8]) {
        let end = start + data.len() as u64;

        let mut left = None;
        let mut right = None;

        if let Some((&begin, bytes)) = self.segments.range(..=start).next_back() {
            let stop = begin + bytes.len() as u64;
            if stop >= start {
                let bytes = self
                    .segments
                    .remove(&begin)
                    .expect("listed segment must exist");
                if begin < start {
                    left = Some((begin, bytes[..(start - begin) as usize].to_vec()));
                }
                if stop > end {
                    right = Some(bytes[(end - begin) as usize..].to_vec());
                }
            }
        }

        let covered: Vec<u64> = self
            .segments
            .range(start..end)
            .map(|(&begin, _)| begin)
            .collect();
        for begin in covered {
            let bytes = self
                .segments
                .remove(&begin)
                .expect("listed segment must exist");
            let stop = begin + bytes.len() as u64;
            if stop > end {
                right = Some(bytes[(end - begin) as usize..].to_vec());
            }
        }

        if right.is_none()
            && self.segments.range(end..).next().map(|(&begin, _)| begin) == Some(end)
        {
            right = self.segments.remove(&end);
        }

        let (begin, left) = match left {
            Some((begin, prefix)) => (begin, Some(prefix)),
            None => (start, None),
        };
        let left_len = left.as_ref().map_or(0, |bytes| bytes.len());
        let right_len = right.as_ref().map_or(0, |bytes| bytes.len());
        let mut combined = Vec::with_capacity(left_len + data.len() + right_len);
        if let Some(prefix) = left {
            combined.extend_from_slice(&prefix);
        }
        combined.extend_from_slice(data);
        if let Some(suffix) = right {
            combined.extend_from_slice(&suffix);
        }
        self.segments.insert(begin, combined);
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod image_tests;
