use std::borrow::Cow;
use std::io::{self, Write};

use lz4_flex::block::{compress, decompress_into};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::types::validate_id;
use crate::{Error, MAX_BATCH_BYTES, MAX_FRAME_BYTES, MAX_MUTATIONS, MAX_VALUE_BYTES};
use crate::{Result, StoreId, Transaction};

mod compact;
mod packing;
pub(crate) use compact::{candidate as compact_candidate, is_compact};
pub use packing::FramePacking;
pub(crate) use packing::{PackWork, PlanWork, is_packed, resolve};

const MAGIC: &[u8] = b"QTF1";
const HEADER: usize = 9;
const HASH: usize = 32;
pub(crate) const MAX_STORED_BYTES: usize = HEADER + MAX_FRAME_BYTES + HASH;
pub const MIN_COMPRESSION_BYTES: usize = 1024;

pub trait CompressionPolicy {
    fn try_compress(&self, plain: &[u8]) -> bool;
}

pub struct RuleCompression;

impl CompressionPolicy for RuleCompression {
    fn try_compress(&self, plain: &[u8]) -> bool {
        plain.len() >= MIN_COMPRESSION_BYTES
    }
}

pub fn minimum_compression_savings(plain_bytes: usize) -> usize {
    256.max(plain_bytes / 20)
}

pub(crate) fn canonical(value: &impl Serialize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    write_canonical(value, &mut bytes)?;
    Ok(bytes)
}

pub(crate) fn canonical_size(value: &impl Serialize) -> Result<usize> {
    write_canonical(value, io::sink())
}

fn write_canonical(value: &impl Serialize, sink: impl Write) -> Result<usize> {
    let mut writer = LimitedWriter { sink, count: 0 };
    serde_json::to_writer(&mut writer, value)
        .map_err(|_| Error::Limit("canonical JSON exceeds frame limit"))?;
    Ok(writer.count)
}

struct LimitedWriter<W> {
    sink: W,
    count: usize,
}

impl<W: Write> Write for LimitedWriter<W> {
    fn write(&mut self, incoming: &[u8]) -> io::Result<usize> {
        if incoming.len() > MAX_FRAME_BYTES - self.count {
            return Err(io::Error::other("frame capacity exceeded"));
        }
        let size = self.sink.write(incoming)?;
        self.count += size;
        Ok(size)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.sink.flush()
    }
}

pub(crate) fn encode(tx: &Transaction, policy: &dyn CompressionPolicy) -> Result<Vec<u8>> {
    pack(&canonical(tx)?, policy)
}

pub(crate) fn pack(plain: &[u8], policy: &dyn CompressionPolicy) -> Result<Vec<u8>> {
    if !(1..=MAX_FRAME_BYTES).contains(&plain.len()) {
        return Err(Error::Limit("plain frame length is out of bounds"));
    }
    let mut codec = 0;
    let mut body = plain;
    let compressed;
    if plain.len() >= MIN_COMPRESSION_BYTES && policy.try_compress(plain) {
        compressed = compress(plain);
        if plain.len().saturating_sub(compressed.len()) >= minimum_compression_savings(plain.len())
        {
            let roundtrip = decompress(&compressed, plain.len())?;
            if roundtrip != plain {
                return Err(Error::Corrupt("compression round-trip mismatch"));
            }
            codec = 1;
            body = &compressed;
        }
    }
    Ok(envelope(codec, plain.len(), body))
}

fn envelope(codec: u8, logical_len: usize, body: &[u8]) -> Vec<u8> {
    let mut stored = Vec::with_capacity(HEADER + body.len() + HASH);
    stored.extend_from_slice(MAGIC);
    stored.push(codec);
    stored.extend_from_slice(&(logical_len as u32).to_be_bytes());
    stored.extend_from_slice(body);
    let digest = Sha256::digest(&stored);
    stored.extend_from_slice(&digest);
    stored
}

pub(crate) fn declared_size(stored: &[u8]) -> Result<usize> {
    if !(HEADER + HASH..=MAX_STORED_BYTES).contains(&stored.len()) || !stored.starts_with(MAGIC) {
        return Err(Error::Corrupt("invalid frame envelope"));
    }
    let len = u32::from_be_bytes(stored[5..9].try_into().expect("checked header length")) as usize;
    let body_len = stored.len() - HEADER - HASH;
    if !(1..=MAX_FRAME_BYTES).contains(&len)
        || match stored[4] {
            0 => body_len != len,
            1 | compact::CODEC | packing::DENSE | packing::REFERENCE => {
                !(1..len).contains(&body_len)
            }
            _ => true,
        }
    {
        return Err(Error::Corrupt("invalid decoded length or codec"));
    }
    Ok(len)
}

pub(crate) fn decode(stored: &[u8], store: StoreId, seq: u64) -> Result<Transaction> {
    if is_packed(stored) {
        return packing::independent(stored, store, seq);
    }
    if is_compact(stored) {
        let len = verify(stored)?;
        return binary(&stored[HEADER..stored.len() - HASH], store, seq, len);
    }
    let body = unpack(stored)?;
    let tx: Transaction =
        serde_json::from_slice(&body).map_err(|_| Error::Corrupt("invalid transaction JSON"))?;
    validate_decoded(&tx, store, seq)?;
    Ok(tx)
}

fn binary(body: &[u8], store: StoreId, seq: u64, len: usize) -> Result<Transaction> {
    let tx = compact::decode(body)?;
    validate_decoded(&tx, store, seq)?;
    if canonical_size(&tx).ok() != Some(len) {
        return Err(Error::Corrupt("compact frame logical length mismatch"));
    }
    Ok(tx)
}

fn verify(stored: &[u8]) -> Result<usize> {
    let len = declared_size(stored)?;
    let (addressed, digest) = stored.split_at(stored.len() - HASH);
    if Sha256::digest(addressed).as_slice() != digest {
        return Err(Error::Corrupt("transaction checksum mismatch"));
    }
    Ok(len)
}

pub(crate) fn unpack(stored: &[u8]) -> Result<Cow<'_, [u8]>> {
    let len = verify(stored)?;
    if is_compact(stored) || is_packed(stored) {
        return Err(Error::Corrupt(
            "compact codec is only valid for transactions",
        ));
    }
    let addressed = &stored[..stored.len() - HASH];
    if stored[4] == 0 {
        Ok(Cow::Borrowed(&addressed[HEADER..]))
    } else {
        Ok(Cow::Owned(decompress(&addressed[HEADER..], len)?))
    }
}

fn decompress(input: &[u8], len: usize) -> Result<Vec<u8>> {
    let mut plain = vec![0; len];
    if decompress_into(input, &mut plain).map_err(|_| Error::Corrupt("invalid compressed frame"))?
        != len
    {
        return Err(Error::Corrupt("decompressed length mismatch"));
    }
    Ok(plain)
}

pub(crate) fn validate_decoded(tx: &Transaction, store: StoreId, seq: u64) -> Result<()> {
    if tx.store_id != store
        || tx.sequence != seq
        || seq == 0
        || tx.events.is_empty()
        || tx.events.len() > MAX_MUTATIONS
        || validate_id(&tx.request_id).is_err()
    {
        return Err(Error::Corrupt("invalid transaction identity or shape"));
    }
    let mut entities = std::collections::BTreeSet::new();
    let mut total = 0;
    for (i, version) in tx.events.iter().enumerate() {
        let body = version.operation.body_bytes();
        total += body + version.entity.len();
        if version.id.transaction != seq
            || usize::from(version.id.ordinal) != i
            || validate_id(&version.entity).is_err()
            || body > MAX_VALUE_BYTES
            || total > MAX_BATCH_BYTES
            || !entities.insert(version.entity.as_str())
            || [version.predecessor, version.prior_live]
                .into_iter()
                .flatten()
                .any(|prior| {
                    !(1..seq).contains(&prior.transaction)
                        || usize::from(prior.ordinal) >= MAX_MUTATIONS
                })
            || (version.prior_live.is_some()
                && (!version.operation.is_deleted() || version.predecessor.is_none()))
        {
            return Err(Error::Corrupt("transaction contains invalid version"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Operation, Version, VersionId};

    struct Never;

    impl CompressionPolicy for Never {
        fn try_compress(&self, _: &[u8]) -> bool {
            false
        }
    }

    fn batch() -> Transaction {
        Transaction {
            store_id: StoreId([3; 16]),
            sequence: 1,
            request_id: "request".into(),
            events: vec![Version {
                id: VersionId {
                    transaction: 1,
                    ordinal: 0,
                },
                entity: "entity".into(),
                event_time: Some(5),
                predecessor: None,
                prior_live: None,
                operation: Operation::Put {
                    payload: "test".repeat(4096),
                },
            }],
        }
    }

    #[test]
    fn encoded_variants_preserve_the_transaction_and_validate_bytes() {
        let tx = batch();
        let raw = encode(&tx, &Never).unwrap();
        let compressed = encode(&tx, &RuleCompression).unwrap();
        assert_eq!(raw[4], 0);
        assert_eq!(compressed[4], 1);
        assert!(compressed.len() < raw.len() / 2);
        for mut encoded in [raw, compressed] {
            assert_eq!(decode(&encoded, tx.store_id, tx.sequence).unwrap(), tx);
            assert!(decode(&encoded, StoreId([4; 16]), tx.sequence).is_err());
            encoded[HEADER + 1] ^= 1;
            assert!(matches!(
                decode(&encoded, tx.store_id, tx.sequence),
                Err(Error::Corrupt("transaction checksum mismatch"))
            ));
        }
    }

    #[test]
    fn corrupt_size_is_rejected_before_decompression() {
        let tx = batch();
        let mut compressed = encode(&tx, &RuleCompression).unwrap();
        compressed[5..9].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(matches!(
            decode(&compressed, tx.store_id, tx.sequence),
            Err(Error::Corrupt("invalid decoded length or codec"))
        ));
    }

    #[test]
    fn size_count_observes_the_same_escaping_as_the_buffered_frame() {
        let mut tx = batch();
        tx.events[0].operation = Operation::Put {
            payload: "e\u{301} 😀\0\n\r\"\\".into(),
        };
        assert_eq!(canonical_size(&tx).unwrap(), canonical(&tx).unwrap().len());
    }
}
