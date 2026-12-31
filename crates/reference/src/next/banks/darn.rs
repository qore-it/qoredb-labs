//! The selected image carries the difference from its predecessor.
//! Union it with the new difference to estimate what its twin lacks.
//! The map only schedules writes. Readback, not the map, proves equality.
use super::{Blob, Error, HEADER, Result};
use std::{collections::BTreeMap, ops::Range};

#[cfg(test)]
mod tests;

const STRIPE: usize = 64;
const MAP_BYTES: usize = STRIPE - HEADER;
pub(super) type Mask = [u8; MAP_BYTES];
const BITS: usize = MAP_BYTES * 8;

fn stripes(len: usize) -> impl Iterator<Item = Range<usize>> {
    (0..len.div_ceil(STRIPE).min(BITS)).map(move |i| {
        let end = if i + 1 == BITS {
            len
        } else {
            ((i + 1) * STRIPE).min(len)
        };
        i * STRIPE..end
    })
}

fn delta(old: &[u8], new: &[u8]) -> Mask {
    let mut mask = [0; MAP_BYTES];
    for (i, r) in stripes(new.len()).enumerate() {
        if old.get(r.clone()) != Some(&new[r]) {
            mask[i / 8] |= 1 << (i % 8);
        }
    }
    mask
}

// Never submit two partial writes to the same 512-byte sector.
fn push(out: &mut Vec<Range<usize>>, range: Range<usize>) {
    if let Some(tail) = out.last_mut()
        && (range.start == tail.end || (tail.end - 1) / 512 == range.start / 512)
    {
        tail.end = range.end;
    } else {
        out.push(range);
    }
}

pub(super) fn predicted(previous: &Mask, current: &Mask, frame_len: usize) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    if frame_len == 0 {
        return out;
    }
    out.push(0..STRIPE.min(frame_len));
    for (i, r) in stripes(frame_len.saturating_sub(STRIPE)).enumerate() {
        if (previous[i / 8] | current[i / 8]) & (1 << (i % 8)) != 0 {
            push(&mut out, STRIPE + r.start..STRIPE + r.end);
        }
    }
    out
}

/// Shortest span covering all differences per sector, joining adjacent runs.
pub(super) fn compared(old: &[u8], new: &[u8]) -> Vec<Range<usize>> {
    assert_eq!(old.len(), new.len());
    let mut out = vec![];
    for (i, (a, b)) in old.chunks(512).zip(new.chunks(512)).enumerate() {
        if let Some(first) = a.iter().zip(b).position(|(x, y)| x != y) {
            let last = a.iter().zip(b).rposition(|(x, y)| x != y).unwrap();
            push(&mut out, i * 512 + first..i * 512 + last + 1);
        }
    }
    out
}

fn parse(data: &[u8]) -> Result<(Mask, &[u8])> {
    let (raw, body) = data
        .split_at_checked(MAP_BYTES)
        .ok_or(Error::Corrupt("short change map"))?;
    let mask: Mask = raw.try_into().unwrap();
    let used = body.len().div_ceil(STRIPE);
    if body.is_empty() || (used..BITS).any(|i| mask[i / 8] & (1 << (i % 8)) != 0) {
        return Err(Error::Corrupt("invalid change map"));
    }
    Ok((mask, body))
}

pub(super) fn body(data: &[u8]) -> Result<Vec<u8>> {
    Ok(parse(data)?.1.to_vec())
}

/// Bounded to this call. Only capture selected pages while applying edits;
/// never retain bodies merely inspected by a query or a guard.
/// Each tree is batch-applied once per switch. The old masks span
/// those applies, but a second replacement of a pair is an error.
#[derive(Default)]
pub(in crate::next) struct History {
    building: bool,
    bytes: u64,
    loaded: BTreeMap<u64, (Blob, Mask, Vec<u8>)>,
    previous: BTreeMap<u64, Mask>,
}

impl History {
    pub fn begin(&mut self) {
        self.building = true;
    }
    pub fn end(&mut self) {
        self.loaded.clear();
        self.bytes = 0;
        self.building = false;
    }
    pub fn selected(&mut self, pin: &Blob, data: &[u8], peak: &mut u64) -> Result<Vec<u8>> {
        let (mask, body) = parse(data)?;
        if self.building {
            let total = super::super::add(self.bytes, pin.bytes)?;
            if total > super::super::journal::MAX_STAGE {
                return Err(Error::Limit("index input workspace"));
            }
            if self
                .loaded
                .insert(pin.id, (pin.clone(), mask, body.to_vec()))
                .is_some()
            {
                return Err(Error::Corrupt("duplicate source page"));
            }
            self.bytes = total;
            *peak = (*peak).max(total);
        }
        Ok(body.to_vec())
    }
    pub fn successor(&mut self, id: u64, prior: Option<&Blob>, body: Vec<u8>) -> Result<Vec<u8>> {
        let mask = if let Some(pin) = prior {
            let (selected, mask, old) = self
                .loaded
                .remove(&pin.id)
                .ok_or(Error::Corrupt("missing selected source"))?;
            if &selected != pin || (id ^ 1) != pin.id || self.previous.insert(id, mask).is_some() {
                return Err(Error::Corrupt("wrong selected source"));
            }
            self.bytes -= pin.bytes;
            delta(&old, &body)
        } else {
            delta(&[], &body)
        };
        let mut result = Vec::with_capacity(MAP_BYTES + body.len());
        result.extend(mask);
        result.extend(body);
        Ok(result)
    }
    pub(super) fn predict(&self, id: u64, raw: &[u8]) -> Result<Vec<Range<usize>>> {
        let previous = self
            .previous
            .get(&id)
            .ok_or(Error::Corrupt("missing predecessor map"))?;
        let (current, _) = parse(raw.get(HEADER..).ok_or(Error::Corrupt("short candidate"))?)?;
        Ok(predicted(previous, &current, raw.len()))
    }
}
