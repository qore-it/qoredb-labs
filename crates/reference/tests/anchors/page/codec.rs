//! Deterministic strict wire form for a bucket page.

use super::{Link, MAGIC, PAGE_LIMIT, Page, validate_page};
use qoredb_goals::canonical::is_sha256;
use std::collections::BTreeMap;

pub(super) fn encode(page: &Page) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    put_u64(&mut out, page.height);
    put_u64(&mut out, page.attempt);
    put_u16(&mut out, page.slot);
    put_u64(&mut out, page.rank);
    put_u64(&mut out, page.through);
    put_optional(&mut out, &page.prev)?;
    put_optional(&mut out, &page.shortcut)?;
    let count = u32::try_from(page.cells.len()).map_err(|_| "malformed page".to_string())?;
    put_u32(&mut out, count);
    for (key, value) in &page.cells {
        put_bytes(&mut out, key.as_bytes())?;
        put_bytes(&mut out, value.as_bytes())?;
    }
    if out.len() > PAGE_LIMIT {
        return Err("page exceeds 16 KiB".into());
    }
    Ok(out)
}

pub(super) fn decode(data: &[u8]) -> Result<Page, String> {
    if data.len() > PAGE_LIMIT {
        return Err("page exceeds 16 KiB".into());
    }
    let mut reader = Reader::new(data);
    if reader.take(4)? != &MAGIC[..] {
        return Err("malformed page".into());
    }
    let height = reader.u64()?;
    let attempt = reader.u64()?;
    let slot = reader.u16()?;
    let rank = reader.u64()?;
    let through = reader.u64()?;
    let prev = reader.optional_link()?;
    let shortcut = reader.optional_link()?;
    let count = reader.u32()? as usize;
    if count > data.len() {
        return Err("malformed page".into());
    }
    let mut cells = BTreeMap::new();
    let mut previous: Option<String> = None;
    for _ in 0..count {
        let key = reader.string()?;
        let value = reader.string()?;
        if let Some(last) = &previous {
            if key == *last {
                return Err("duplicate key".into());
            }
            if key < *last {
                return Err("malformed page order".into());
            }
        }
        previous = Some(key.clone());
        cells.insert(key, value);
    }
    if reader.at != data.len() {
        return Err("malformed page".into());
    }
    let page = Page {
        height,
        attempt,
        slot,
        rank,
        through,
        prev,
        shortcut,
        cells,
    };
    validate_page(&page)?;
    Ok(page)
}

fn put_optional(out: &mut Vec<u8>, link: &Option<Link>) -> Result<(), String> {
    match link {
        None => {
            out.push(0);
            Ok(())
        }
        Some(link) => {
            out.push(1);
            put_u64(out, link.height);
            put_u64(out, link.attempt);
            put_u16(out, link.slot);
            put_u64(out, link.rank);
            put_u64(out, link.through);
            put_bytes(out, link.digest.as_bytes())
        }
    }
}

fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) -> Result<(), String> {
    let len = u32::try_from(bytes.len()).map_err(|_| "malformed input".to_string())?;
    let end = out
        .len()
        .checked_add(4)
        .and_then(|n| n.checked_add(bytes.len()))
        .unwrap_or(usize::MAX);
    if end > PAGE_LIMIT {
        return Err("page exceeds 16 KiB".into());
    }
    put_u32(out, len);
    out.extend_from_slice(bytes);
    Ok(())
}

fn put_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], String> {
        let end = self
            .at
            .checked_add(len)
            .ok_or_else(|| "truncated page".to_string())?;
        if end > self.data.len() {
            return Err("truncated page".into());
        }
        let bytes = &self.data[self.at..end];
        self.at = end;
        Ok(bytes)
    }

    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, String> {
        let bytes = self.take(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self) -> Result<u32, String> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn u64(&mut self) -> Result<u64, String> {
        let bytes = self.take(8)?;
        Ok(u64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    fn bytes(&mut self) -> Result<&'a [u8], String> {
        let len = usize::try_from(self.u32()?).map_err(|_| "malformed page".to_string())?;
        self.take(len)
    }

    fn string(&mut self) -> Result<String, String> {
        let bytes = self.bytes()?;
        String::from_utf8(bytes.to_vec()).map_err(|_| "malformed utf8".to_string())
    }

    fn optional_link(&mut self) -> Result<Option<Link>, String> {
        match self.byte()? {
            0 => Ok(None),
            1 => {
                let height = self.u64()?;
                let attempt = self.u64()?;
                let slot = self.u16()?;
                let rank = self.u64()?;
                let through = self.u64()?;
                let digest = self.string()?;
                if !is_sha256(&digest) {
                    return Err("malformed digest".into());
                }
                Ok(Some(Link {
                    height,
                    attempt,
                    slot,
                    digest,
                    rank,
                    through,
                }))
            }
            _ => Err("malformed page".into()),
        }
    }
}
