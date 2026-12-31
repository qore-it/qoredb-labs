//! Canonical checked binary page format for [`Node`].
//!
//! The encoding is little-endian and omits node-level fences and count,
//! which are derived from the ordered rows or ordered child links on decode.
//! Child link metadata is retained verbatim, with the digest encoded as the
//! 32 bytes represented by its 64 lowercase hexadecimal characters.

use super::super::INDEX_BANK_BYTES;
use super::super::{Blob, Error, Lane, Result};
use super::{
    Link, MAX_CHILDREN, MAX_HEIGHT, MAX_KEY, MAX_ROWS, MAX_VALUE, Node, Row, validate_node,
};

const MAGIC: &[u8; 8] = b"QDBWEFTP";
const VERSION: u16 = 1;
const HEADER: usize = 8 + 2 + 4 + 2;
const ROW_HEAD: usize = 2 + 2;
const LINK_HEAD: usize = 8 + 8 + 4 + 32 + 4 + 8 + 2 + 2;
const MAX_ENCODED: usize = INDEX_BANK_BYTES as usize - super::super::banks::HEADER;

struct Reader<'a> {
    raw: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(raw: &'a [u8]) -> Self {
        Self { raw, pos: 0 }
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or(Error::Corrupt("compact length"))?;
        let bytes = self
            .raw
            .get(self.pos..end)
            .ok_or(Error::Corrupt("compact truncated"))?;
        self.pos = end;
        Ok(bytes)
    }

    fn u16(&mut self) -> Result<u16> {
        let bytes = self.take(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self) -> Result<u32> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn u64(&mut self) -> Result<u64> {
        let bytes = self.take(8)?;
        Ok(u64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    fn done(&self) -> Result<()> {
        if self.pos == self.raw.len() {
            Ok(())
        } else {
            Err(Error::Corrupt("compact trailing bytes"))
        }
    }
}

fn lower_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

fn parse_digest(text: &str) -> Result<[u8; 32]> {
    let bytes = text.as_bytes();
    if bytes.len() != 64 {
        return Err(Error::Corrupt("child digest"));
    }
    let mut out = [0u8; 32];
    for (index, pair) in bytes.as_chunks::<2>().0.iter().enumerate() {
        let hi = lower_nibble(pair[0]).ok_or(Error::Corrupt("child digest"))?;
        let lo = lower_nibble(pair[1]).ok_or(Error::Corrupt("child digest"))?;
        out[index] = (hi << 4) | lo;
    }
    Ok(out)
}

fn format_digest(raw: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in raw {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn check_pin(pin: &Blob) -> Result<()> {
    pin.validate()?;
    let min = (super::super::banks::HEADER + HEADER + ROW_HEAD) as u64;
    if !(min..=INDEX_BANK_BYTES).contains(&pin.bytes) {
        return Err(Error::Corrupt("compact child length"));
    }
    Ok(())
}

fn add_size(size: &mut usize, extra: usize) -> Result<()> {
    *size = size
        .checked_add(extra)
        .ok_or(Error::Limit("compact page size"))?;
    if *size > MAX_ENCODED {
        return Err(Error::Limit("compact page size"));
    }
    Ok(())
}

fn encoded_size(node: &Node) -> Result<usize> {
    let mut size = HEADER;
    if node.level == 1 {
        for row in &node.rows {
            add_size(&mut size, ROW_HEAD)?;
            add_size(&mut size, row.k.len())?;
            add_size(&mut size, row.v.len())?;
        }
    } else {
        for link in &node.children {
            add_size(&mut size, LINK_HEAD)?;
            add_size(&mut size, link.lo.len())?;
            add_size(&mut size, link.hi.len())?;
        }
    }
    Ok(size)
}

fn put_len(out: &mut Vec<u8>, len: usize) -> Result<()> {
    let value = u16::try_from(len).map_err(|_| Error::Limit("compact length"))?;
    out.extend_from_slice(&value.to_le_bytes());
    Ok(())
}

/// Validate and encode a node into its canonical bounded page representation.
pub(super) fn encode(node: &Node) -> Result<Vec<u8>> {
    validate_node(node)?;
    let size = encoded_size(node)?;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&node.level.to_le_bytes());
    if node.level == 1 {
        put_len(&mut out, node.rows.len())?;
        for row in &node.rows {
            put_len(&mut out, row.k.len())?;
            put_len(&mut out, row.v.len())?;
            out.extend_from_slice(&row.k);
            out.extend_from_slice(&row.v);
        }
    } else {
        put_len(&mut out, node.children.len())?;
        for link in &node.children {
            check_pin(&link.pin)?;
            let digest = parse_digest(&link.pin.digest)?;
            out.extend_from_slice(&link.pin.revision.to_le_bytes());
            out.extend_from_slice(&link.pin.id.to_le_bytes());
            let size =
                u32::try_from(link.pin.bytes).map_err(|_| Error::Limit("child page bytes"))?;
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&digest);
            out.extend_from_slice(&link.level.to_le_bytes());
            out.extend_from_slice(&link.count.to_le_bytes());
            put_len(&mut out, link.lo.len())?;
            put_len(&mut out, link.hi.len())?;
            out.extend_from_slice(&link.lo);
            out.extend_from_slice(&link.hi);
        }
    }
    debug_assert_eq!(out.len(), size);
    Ok(out)
}

/// Decode and validate a canonical page representation into a node.
pub(super) fn decode(raw: &[u8]) -> Result<Node> {
    if raw.len() > MAX_ENCODED {
        return Err(Error::Corrupt("compact page size"));
    }
    let mut reader = Reader::new(raw);
    if reader.take(MAGIC.len())? != MAGIC {
        return Err(Error::Corrupt("compact magic"));
    }
    if reader.u16()? != VERSION {
        return Err(Error::Corrupt("compact version"));
    }
    let level = reader.u32()?;
    if level == 0 || level > MAX_HEIGHT {
        return Err(Error::Corrupt("node level"));
    }
    let count = reader.u16()? as usize;
    if level == 1 {
        if count == 0 || count > MAX_ROWS {
            return Err(Error::Corrupt("leaf rows"));
        }
        let mut rows = Vec::with_capacity(count);
        for _ in 0..count {
            let key_len = reader.u16()? as usize;
            let val_len = reader.u16()? as usize;
            if key_len > MAX_KEY {
                return Err(Error::Corrupt("leaf key"));
            }
            if val_len > MAX_VALUE {
                return Err(Error::Corrupt("leaf value"));
            }
            let k = reader.take(key_len)?.to_vec();
            let v = reader.take(val_len)?.to_vec();
            rows.push(Row { k, v });
        }
        reader.done()?;
        let lo = rows[0].k.clone();
        let hi = rows[rows.len() - 1].k.clone();
        let node = Node {
            level,
            count: rows.len() as u64,
            lo,
            hi,
            rows,
            children: Vec::new(),
        };
        validate_node(&node)?;
        Ok(node)
    } else {
        if !(2..=MAX_CHILDREN).contains(&count) {
            return Err(Error::Corrupt("inner children"));
        }
        let mut children = Vec::with_capacity(count);
        let mut total = 0u64;
        for _ in 0..count {
            let revision = reader.u64()?;
            let id = reader.u64()?;
            let bytes = u64::from(reader.u32()?);
            let mut digest = [0u8; 32];
            digest.copy_from_slice(reader.take(32)?);
            let pin = Blob {
                lane: Lane::Index,
                revision,
                id,
                bytes,
                digest: format_digest(&digest),
            };
            check_pin(&pin)?;
            let child_level = reader.u32()?;
            let child_count = reader.u64()?;
            let lo_len = reader.u16()? as usize;
            let hi_len = reader.u16()? as usize;
            if lo_len > MAX_KEY || hi_len > MAX_KEY {
                return Err(Error::Corrupt("child key"));
            }
            let lo = reader.take(lo_len)?.to_vec();
            let hi = reader.take(hi_len)?.to_vec();
            total = total
                .checked_add(child_count)
                .ok_or(Error::Corrupt("inner count"))?;
            children.push(Link {
                pin,
                level: child_level,
                count: child_count,
                lo,
                hi,
            });
        }
        reader.done()?;
        let lo = children[0].lo.clone();
        let hi = children[children.len() - 1].hi.clone();
        let node = Node {
            level,
            count: total,
            lo,
            hi,
            rows: Vec::new(),
            children,
        };
        validate_node(&node)?;
        Ok(node)
    }
}

#[cfg(test)]
mod tests;
