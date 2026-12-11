use std::borrow::Cow;

use super::MAX_DELTA_BYTES;
use super::disk::{checked, sign};
use super::image::Change;
use crate::{Error, Result, frame};

const MAGIC: &[u8] = b"QCD1";
const HASH_BYTES: usize = 32;

pub(super) struct Encoded {
    pub bytes: Vec<u8>,
    pub anchor: [u8; HASH_BYTES],
}

pub(super) fn encode(
    index: u64,
    previous: [u8; HASH_BYTES],
    changes: &[Change],
) -> Result<Encoded> {
    if changes.is_empty() {
        return Err(Error::Corrupt("decision produced no catalog delta"));
    }
    let mut bytes = MAGIC.to_vec();
    bytes.extend_from_slice(&index.to_be_bytes());
    bytes.extend_from_slice(&previous);
    for change in changes {
        match change {
            Change::Resize(len) => {
                reserve(&bytes, 9)?;
                bytes.push(0);
                bytes.extend_from_slice(&len.to_be_bytes());
            }
            Change::Write {
                offset,
                bytes: data,
            } => {
                let len = u32::try_from(data.len())
                    .map_err(|_| Error::Limit("catalog delta write is too large"))?;
                reserve(&bytes, 13 + data.len())?;
                bytes.push(1);
                bytes.extend_from_slice(&offset.to_be_bytes());
                bytes.extend_from_slice(&len.to_be_bytes());
                bytes.extend_from_slice(data);
            }
        }
    }
    let anchor = sign(&mut bytes, MAX_DELTA_BYTES)?;
    Ok(Encoded { bytes, anchor })
}

fn reserve(bytes: &[u8], added: usize) -> Result<()> {
    if added > MAX_DELTA_BYTES - HASH_BYTES - bytes.len() {
        return Err(Error::Limit("catalog delta exceeds the replay byte bound"));
    }
    Ok(())
}

pub(super) fn lossless(raw: Encoded) -> Result<Encoded> {
    let packed = frame::pack(&raw.bytes, &frame::RuleCompression)?;
    if packed.len() < raw.bytes.len() {
        Ok(Encoded {
            bytes: packed,
            anchor: raw.anchor,
        })
    } else {
        Ok(raw)
    }
}

pub(super) fn decode(
    stored: &[u8],
    index: u64,
    previous: [u8; HASH_BYTES],
    mut apply: impl FnMut(Change) -> Result<()>,
) -> Result<[u8; HASH_BYTES]> {
    if stored.len() > MAX_DELTA_BYTES {
        return Err(Error::Corrupt("encoded catalog delta exceeds read bound"));
    }
    let raw = if stored.starts_with(MAGIC) {
        Cow::Borrowed(stored)
    } else {
        if frame::declared_size(stored)? > MAX_DELTA_BYTES {
            return Err(Error::Corrupt("decoded catalog delta exceeds replay bound"));
        }
        frame::unpack(stored)?
    };
    let mut body = checked(&raw, MAGIC)?;
    if number(&mut body)? != index || take(&mut body, HASH_BYTES)? != previous || body.is_empty() {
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
        apply(change)?;
    }
    Ok(raw[raw.len() - HASH_BYTES..]
        .try_into()
        .expect("verified digest"))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::two_unit::checkpoint::disk::GENESIS;

    #[test]
    fn lossless_envelope_preserves_changes_and_anchor() {
        let changes = [
            Change::Resize(65536),
            Change::Write {
                offset: 17,
                bytes: vec![b'x'; 16384],
            },
        ];
        let raw = encode(1, GENESIS, &changes).unwrap();
        let (raw_len, expected) = (raw.bytes.len(), raw.anchor);
        let packed = lossless(raw).unwrap();
        assert!(packed.bytes.len() < raw_len);
        let mut decoded = Vec::new();
        let anchor = decode(&packed.bytes, 1, GENESIS, |change| {
            decoded.push(change);
            Ok(())
        })
        .unwrap();
        assert_eq!(decoded, changes);
        assert_eq!(anchor, expected);
        assert!(decode(&packed.bytes, 2, GENESIS, |_| Ok(())).is_err());
    }

    #[test]
    fn encoded_and_decoded_limits_are_independent() {
        let packed =
            frame::pack(&vec![b'x'; MAX_DELTA_BYTES + 1], &frame::RuleCompression).unwrap();
        assert!(packed.len() <= MAX_DELTA_BYTES);
        assert!(matches!(
            decode(&packed, 1, GENESIS, |_| panic!(
                "oversized delta must not replay"
            )),
            Err(Error::Corrupt("decoded catalog delta exceeds replay bound"))
        ));
        assert!(matches!(
            decode(&vec![0; MAX_DELTA_BYTES + 1], 1, GENESIS, |_| panic!(
                "must not replay"
            )),
            Err(Error::Corrupt("encoded catalog delta exceeds read bound"))
        ));
    }
}
