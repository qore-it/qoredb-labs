//! Standalone differential recipe for one tree node against one base node.
//!
//! The recipe carries no frame, address or base pin. Its format is:
//!
//! * the fixed 16-byte canonical compact header of the target node
//!   (magic, version, level and item count), then
//! * one operation byte per target item, in target order:
//!   * `0..=15` copies the exact whole base item at that base ordinal
//!     (rows for leaves, child links for inner nodes), with no payload;
//!   * `16` is a literal followed by the complete canonical compact item.
//!
//! Canonical row and link items are self-delimiting (bounded key/value
//! lengths for rows, fixed fields and bounded fence lengths for links), so
//! no extra literal length is carried. Decode rebuilds the canonical compact
//! page and delegates final validation to [`compact::decode`]. A recipe
//! applies directly to its supplied base and never to another differential;
//! malformed tags, invalid base ordinals, wrong kinds or levels, missing or
//! trailing bytes and oversized inputs are refused.

use super::super::super::INDEX_BANK_BYTES;
use super::super::{Error, MAX_CHILDREN, MAX_KEY, MAX_ROWS, MAX_VALUE, Node, Result, compact};

const HEADER: usize = 16;
const COUNT_AT: usize = 14;
const LINK_FIXED: usize = 64;
const LITERAL: u8 = 16;
const MAX_RECIPE: usize = INDEX_BANK_BYTES as usize;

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
            .ok_or(Error::Corrupt("recipe length"))?;
        let bytes = self
            .raw
            .get(self.pos..end)
            .ok_or(Error::Corrupt("recipe truncated"))?;
        self.pos = end;
        Ok(bytes)
    }

    fn u16(&mut self) -> Result<u16> {
        let bytes = self.take(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn done(&self) -> Result<()> {
        if self.pos == self.raw.len() {
            Ok(())
        } else {
            Err(Error::Corrupt("recipe trailing bytes"))
        }
    }
}

fn item_count(node: &Node) -> usize {
    if node.level == 1 {
        node.rows.len()
    } else {
        node.children.len()
    }
}

// Split a canonical compact page into exact item byte slices after its header.
fn items(raw: &[u8], level: u32, count: usize) -> Result<Vec<&[u8]>> {
    if raw.len() < HEADER {
        return Err(Error::Corrupt("recipe compact header"));
    }
    let mut reader = Reader::new(&raw[HEADER..]);
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push(literal(&mut reader, level)?);
    }
    reader.done()?;
    Ok(out)
}

fn literal<'a>(reader: &mut Reader<'a>, level: u32) -> Result<&'a [u8]> {
    let start = reader.pos;
    if level == 1 {
        let key = reader.u16()? as usize;
        let val = reader.u16()? as usize;
        if key > MAX_KEY || val > MAX_VALUE {
            return Err(Error::Corrupt("recipe literal row"));
        }
        reader.take(key)?;
        reader.take(val)?;
    } else {
        reader.take(LINK_FIXED)?;
        let lo = reader.u16()? as usize;
        let hi = reader.u16()? as usize;
        if lo > MAX_KEY || hi > MAX_KEY {
            return Err(Error::Corrupt("recipe literal link"));
        }
        reader.take(lo)?;
        reader.take(hi)?;
    }
    let raw = reader.raw;
    Ok(&raw[start..reader.pos])
}

/// Build a deterministic recipe turning `base` into `target`.
///
/// Both nodes must be valid canonical nodes of the same level. Every target
/// item equal to a base item is encoded as that base ordinal; all other
/// items are literal canonical bytes.
pub(super) fn encode(base: &Node, target: &Node) -> Result<Vec<u8>> {
    let base_raw = compact::encode(base)?;
    let target_raw = compact::encode(target)?;
    if base.level != target.level {
        return Err(Error::Corrupt("recipe node level"));
    }
    let base_items = items(&base_raw, base.level, item_count(base))?;
    let target_items = items(&target_raw, target.level, item_count(target))?;
    let mut out = Vec::with_capacity(target_raw.len() + target_items.len());
    out.extend_from_slice(&target_raw[..HEADER]);
    for item in target_items {
        if let Some(index) = base_items.iter().position(|old| *old == item) {
            if index >= usize::from(LITERAL) {
                return Err(Error::Corrupt("recipe ordinal"));
            }
            let tag = u8::try_from(index).map_err(|_| Error::Corrupt("recipe ordinal"))?;
            debug_assert!(tag < LITERAL);
            out.push(tag);
        } else {
            out.push(LITERAL);
            out.extend_from_slice(item);
        }
    }
    Ok(out)
}

/// Apply `recipe` to `base`, validating every field and the final node.
pub(super) fn decode(base: &Node, recipe: &[u8]) -> Result<Node> {
    if recipe.len() > MAX_RECIPE {
        return Err(Error::Corrupt("recipe size"));
    }
    let base_raw = compact::encode(base)?;
    let base_items = items(&base_raw, base.level, item_count(base))?;
    let mut reader = Reader::new(recipe);
    let header = reader.take(HEADER)?;

    // Require the same magic, codec version and tree level as the checked base.
    if header[..COUNT_AT] != base_raw[..COUNT_AT] {
        return Err(Error::Corrupt("recipe header"));
    }
    let level = base.level;
    let count = usize::from(u16::from_le_bytes([header[COUNT_AT], header[COUNT_AT + 1]]));
    if level == 1 {
        if count == 0 || count > MAX_ROWS {
            return Err(Error::Corrupt("recipe leaf rows"));
        }
    } else if !(2..=MAX_CHILDREN).contains(&count) {
        return Err(Error::Corrupt("recipe inner children"));
    }

    let mut out = Vec::with_capacity(recipe.len().max(HEADER));
    out.extend_from_slice(header);
    for _ in 0..count {
        let tag = reader.take(1)?[0];
        let item = if tag < LITERAL {
            base_items
                .get(usize::from(tag))
                .copied()
                .ok_or(Error::Corrupt("recipe copy index"))?
        } else if tag == LITERAL {
            literal(&mut reader, level)?
        } else {
            return Err(Error::Corrupt("recipe tag"));
        };
        out.extend_from_slice(item);
    }
    reader.done()?;
    compact::decode(&out)
}

#[cfg(test)]
mod tests;
