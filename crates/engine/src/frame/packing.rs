//! Self-contained entropy coding, or one same-key predecessor in this range.
use super::*;
use crate::Operation;
use serde::Deserialize;
use zstd::{bulk, zstd_safe};

mod planner;
pub(crate) use planner::PlanWork;

pub(super) const DENSE: u8 = 3;
pub(super) const REFERENCE: u8 = 4;
const LINK: usize = 8 + HASH;
const LIMIT: usize = 32 * 1024;
const LEVEL: i32 = 3;

#[derive(Copy, Clone, Default, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FramePacking {
    #[default]
    Off,
    Independent,
    Temporal,
    Planned,
    Adaptive,
}

impl FramePacking {
    pub(crate) fn plans(self) -> bool {
        matches!(self, Self::Planned | Self::Adaptive)
    }
}

#[derive(Default, Copy, Clone)]
pub(crate) struct PackWork {
    pub input_bytes: u64,
    pub independent: u64,
    pub temporal: u64,
    pub anchor_bytes: u64,
}

pub(crate) fn is_packed(raw: &[u8]) -> bool {
    matches!(raw.get(4), Some(&DENSE) | Some(&REFERENCE)) && raw.starts_with(MAGIC)
}

fn inflate(stream: &[u8], dictionary: &[u8], logical: usize) -> Result<Vec<u8>> {
    let bad = || Error::Corrupt("invalid packed transaction");
    if !stream.starts_with(&[0x28, 0xb5, 0x2f, 0xfd])
        || zstd_safe::find_frame_compressed_size(stream) != Ok(stream.len())
    {
        return Err(bad());
    }
    let size = zstd_safe::get_frame_content_size(stream)
        .ok()
        .flatten()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n > stream.len() && *n < logical)
        .ok_or_else(bad)?;
    let mut decoder = bulk::Decompressor::with_dictionary(dictionary).map_err(|_| bad())?;
    decoder
        .set_parameter(zstd_safe::DParameter::WindowLogMax(23))
        .map_err(|_| bad())?;
    let mut result = vec![0; size];
    if decoder
        .decompress_to_buffer(stream, &mut result[..])
        .map_err(|_| bad())?
        != size
    {
        return Err(bad());
    }
    Ok(result)
}

pub(super) fn independent(stored: &[u8], store: StoreId, seq: u64) -> Result<Transaction> {
    let logical = verify(stored)?;
    if stored[4] != DENSE {
        return Err(Error::Corrupt("unresolved temporal reference"));
    }
    let body = inflate(&stored[HEADER..stored.len() - HASH], &[], logical)?;
    binary(&body, store, seq, logical)
}

fn single_put(tx: &Transaction) -> bool {
    tx.events.len() == 1 && matches!(tx.events[0].operation, Operation::Put { .. })
}

fn related(tx: &Transaction, base: &Transaction) -> bool {
    single_put(tx)
        && single_put(base)
        && tx.events[0].entity == base.events[0].entity
        && tx.events[0].predecessor == Some(base.events[0].id)
}

fn dictionary(base: &Transaction) -> Vec<u8> {
    // Fixed prefix prevents payload bytes being interpreted as a trained dictionary header.
    let mut dict = b"QAD1".to_vec();
    dict.extend(compact::encode(base));
    dict
}

fn allowed_anchor(raw: &[u8], logical: usize) -> Result<bool> {
    let size = declared_size(raw)?;
    Ok(raw[4] != REFERENCE && size <= LIMIT && size <= 2 * logical)
}

pub(crate) fn resolve<T: AsRef<[u8]>>(
    raw: &[u8],
    store: StoreId,
    seq: u64,
    load: impl FnOnce(u64) -> Result<T>,
) -> Result<Option<Vec<u8>>> {
    if raw.get(4) != Some(&REFERENCE) || !raw.starts_with(MAGIC) {
        return Ok(None);
    }
    let logical = verify(raw)?;
    let body = &raw[HEADER..raw.len() - HASH];
    if logical > LIMIT || body.len() <= LINK {
        return Err(Error::Corrupt("invalid temporal header"));
    }
    let prior = u64::from_be_bytes(body[..8].try_into().expect("checked reference"));
    if !(1..seq).contains(&prior) || seq - prior >= crate::partition::MAX_ROWS as u64 {
        return Err(Error::Corrupt("invalid temporal position"));
    }
    let anchor = load(prior)?;
    let base = anchor.as_ref();
    if !allowed_anchor(base, logical)? || Sha256::digest(base).as_slice() != &body[8..LINK] {
        return Err(Error::Corrupt("invalid temporal anchor"));
    }
    let previous = decode(base, store, prior)?;
    let decoded = inflate(&body[LINK..], &dictionary(&previous), logical)?;
    let tx = binary(&decoded, store, seq, logical)?;
    if !related(&tx, &previous) || decoded.len() <= body.len() {
        return Err(Error::Corrupt("invalid temporal dependency"));
    }
    Ok(Some(envelope(compact::CODEC, logical, &decoded)))
}

fn compress(body: &[u8], dict: &[u8]) -> Result<Vec<u8>> {
    bulk::Compressor::with_dictionary(LEVEL, dict)
        .and_then(|mut c| c.compress(body))
        .map_err(|e| Error::Storage(format!("sealed frame compression: {e}")))
}

fn reference(
    tx: &Transaction,
    body: &[u8],
    logical: usize,
    base: &[u8],
    best: usize,
) -> Result<Option<Vec<u8>>> {
    if logical > LIMIT || !single_put(tx) || !allowed_anchor(base, logical)? {
        return Ok(None);
    }
    let Some(id) = tx.events[0].predecessor else {
        return Ok(None);
    };
    let previous = decode(base, tx.store_id, id.transaction)?;
    if !related(tx, &previous) {
        return Ok(None);
    }
    let stream = compress(body, &dictionary(&previous))?;
    let size = HEADER + LINK + stream.len() + HASH;
    if size + 64.max(best.div_ceil(8)) > best {
        return Ok(None);
    }
    let mut payload = Vec::with_capacity(LINK + stream.len());
    payload.extend(id.transaction.to_be_bytes());
    payload.extend(Sha256::digest(base));
    payload.extend(stream);
    let delta = envelope(REFERENCE, logical, &payload);
    let verified = resolve(&delta, tx.store_id, tx.sequence, |_| Ok(base))?
        .ok_or(Error::Corrupt("missing packed reference"))?;
    if verified != envelope(compact::CODEC, logical, body) {
        return Err(Error::Corrupt("temporal frame round-trip mismatch"));
    }
    Ok(Some(delta))
}

impl PackWork {
    pub(crate) fn select(
        &mut self,
        mode: FramePacking,
        tx: &Transaction,
        original: &[u8],
        compact_size: usize,
        anchor: Option<&[u8]>,
    ) -> Result<Option<Vec<u8>>> {
        if mode == FramePacking::Off {
            return Ok(None);
        }
        self.input_bytes += compact_size as u64;
        let logical = declared_size(original)?;
        let body = compact::encode(tx);
        let compressed = compress(&body, &[])?;
        let mut selected = (compressed.len() + HEADER + HASH < compact_size
            && compressed.len() < body.len())
        .then(|| envelope(DENSE, logical, &compressed));
        let best = selected.as_ref().map_or(compact_size, Vec::len);
        if mode == FramePacking::Temporal
            && let Some(base) = anchor
            && let Some(delta) = reference(tx, &body, logical, base, best)?
        {
            self.anchor_bytes += base.len() as u64;
            self.temporal += 1;
            selected = Some(delta);
        } else if let Some(stored) = &selected {
            if independent(stored, tx.store_id, tx.sequence)? != *tx {
                return Err(Error::Corrupt("independent frame round-trip mismatch"));
            }
            self.independent += 1;
        }
        if selected.is_some() && canonical(tx)?.as_slice() != unpack(original)?.as_ref() {
            return Err(Error::Corrupt("noncanonical packing source"));
        }
        Ok(selected)
    }
}

#[cfg(test)]
mod tests;
