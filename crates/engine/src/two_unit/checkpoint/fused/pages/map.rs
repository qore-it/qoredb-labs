//! Fixed three-level 64-way page map: 4 KiB nodes, typed hashed child
//! references and an authenticated generation header.
//!
//! A node at level `L` and index `I` covers child indices `[I * 64, I * 64 + 64)`.
//! Every entry bakes in its child's level and index, so a node moved to another
//! position fails validation instead of serving the wrong catalog bytes. An
//! absent entry denotes an all-zero subtree; a referenced object whose digest,
//! level or index disagrees fails closed.

use sha2::{Digest, Sha256};

use crate::two_unit::checkpoint::MAX_IMAGE_BYTES;
use crate::two_unit::checkpoint::image::PAGE_BYTES;
use crate::{Error, Result};

pub(super) const PAGE: u64 = 4096;
const _: () = assert!(PAGE_BYTES as u64 == PAGE);

pub(super) const FANOUT: u64 = 64;
pub(super) const ROOT_LEVEL: u8 = 2;
pub(super) const CAPACITY: u64 = FANOUT * FANOUT * FANOUT;

/// Bounds this prototype enforces instead of reclaiming packs.
pub(super) const MAX_PACK_BYTES: u64 = 72 * 1024 * 1024;
pub(super) const MAX_GENERATIONS: u64 = 1024;

pub(super) const MAGIC: &[u8; 4] = b"QPI1";
const VERSION: u32 = 1;
const ROOT_AT: usize = 88;
const ENTRY_BYTES: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Kind {
    Hole,
    Data,
    Map,
}

/// One entry of a map node, or the root pointer of a generation header.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Ref {
    pub(super) kind: Kind,
    pub(super) level: u8,
    pub(super) index: u64,
    pub(super) generation: u64,
    pub(super) block: u64,
    pub(super) hash: [u8; 32],
}

impl Ref {
    pub(super) const HOLE: Self = Self {
        kind: Kind::Hole,
        level: 0,
        index: 0,
        generation: 0,
        block: 0,
        hash: [0; 32],
    };

    pub(super) fn data(index: u64, generation: u64, block: u64, hash: [u8; 32]) -> Self {
        Self {
            kind: Kind::Data,
            level: 0,
            index,
            generation,
            block,
            hash,
        }
    }

    pub(super) fn node(level: u8, index: u64, generation: u64, block: u64, hash: [u8; 32]) -> Self {
        Self {
            kind: Kind::Map,
            level,
            index,
            generation,
            block,
            hash,
        }
    }

    pub(super) fn is_hole(self) -> bool {
        self.kind == Kind::Hole
    }

    fn encode(self, out: &mut [u8]) {
        out[0] = match self.kind {
            Kind::Hole => 0,
            Kind::Data => 1,
            Kind::Map => 2,
        };
        out[1] = self.level;
        out[2] = 0;
        out[3] = 0;
        put(out, 4, self.index);
        put(out, 12, self.generation);
        put(out, 20, self.block);
        out[28..60].copy_from_slice(&self.hash);
        out[60..64].fill(0);
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        let kind = match bytes[0] {
            0 => Kind::Hole,
            1 => Kind::Data,
            2 => Kind::Map,
            _ => return None,
        };
        if bytes[2] != 0 || bytes[3] != 0 || bytes[60..64].iter().any(|byte| *byte != 0) {
            return None;
        }
        let mut hash = [0; 32];
        hash.copy_from_slice(&bytes[28..60]);
        let reference = Self {
            kind,
            level: bytes[1],
            index: get(bytes, 4),
            generation: get(bytes, 12),
            block: get(bytes, 20),
            hash,
        };
        match kind {
            Kind::Hole => (reference == Self::HOLE).then_some(reference),
            Kind::Data => (reference.level == 0).then_some(reference),
            Kind::Map => Some(reference),
        }
    }
}

/// One 4 KiB map node.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Node {
    entries: [Ref; FANOUT as usize],
}

impl Node {
    pub(super) fn empty() -> Self {
        Self {
            entries: [Ref::HOLE; FANOUT as usize],
        }
    }

    pub(super) fn entry(&self, slot: usize) -> Ref {
        self.entries[slot]
    }

    pub(super) fn set(&mut self, slot: usize, entry: Ref) {
        self.entries[slot] = entry;
    }

    pub(super) fn is_empty(&self) -> bool {
        self.entries.iter().all(|entry| entry.is_hole())
    }

    pub(super) fn encode(&self) -> [u8; PAGE_BYTES] {
        let mut bytes = [0; PAGE_BYTES];
        for (slot, entry) in self.entries.iter().enumerate() {
            entry.encode(&mut bytes[slot * ENTRY_BYTES..(slot + 1) * ENTRY_BYTES]);
        }
        bytes
    }

    pub(super) fn decode(bytes: &[u8; PAGE_BYTES]) -> Option<Self> {
        let mut node = Self::empty();
        for slot in 0..FANOUT as usize {
            let span = &bytes[slot * ENTRY_BYTES..(slot + 1) * ENTRY_BYTES];
            node.entries[slot] = Ref::decode(span)?;
        }
        Some(node)
    }

    /// Every non-hole entry must name the child slot derived from this position.
    pub(super) fn matches_position(&self, level: u8, index: u64) -> bool {
        let first = index * FANOUT;
        self.entries
            .iter()
            .enumerate()
            .all(|(slot, entry)| match entry.kind {
                Kind::Hole => *entry == Ref::HOLE,
                Kind::Data => level == 0 && entry.level == 0 && entry.index == first + slot as u64,
                Kind::Map => {
                    level > 0 && entry.level == level - 1 && entry.index == first + slot as u64
                }
            })
    }
}

/// Authenticated 4 KiB generation header.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Header {
    pub(super) generation: u64,
    pub(super) tip: u64,
    pub(super) anchor: [u8; 32],
    pub(super) len: u64,
    pub(super) end: u64,
    pub(super) data_blocks: u64,
    pub(super) map_blocks: u64,
    pub(super) root: Ref,
}

impl Header {
    pub(super) fn encode(&self) -> [u8; PAGE_BYTES] {
        let mut bytes = [0; PAGE_BYTES];
        bytes[..4].copy_from_slice(MAGIC);
        bytes[4..8].copy_from_slice(&VERSION.to_le_bytes());
        put(&mut bytes, 8, self.generation);
        put(&mut bytes, 16, self.tip);
        bytes[24..56].copy_from_slice(&self.anchor);
        put(&mut bytes, 56, self.len);
        put(&mut bytes, 64, self.end);
        put(&mut bytes, 72, self.data_blocks);
        put(&mut bytes, 80, self.map_blocks);
        self.root.encode(&mut bytes[ROOT_AT..ROOT_AT + ENTRY_BYTES]);
        bytes
    }

    pub(super) fn decode(bytes: &[u8; PAGE_BYTES]) -> Option<Self> {
        if &bytes[..4] != MAGIC || u32::from_le_bytes(bytes[4..8].try_into().ok()?) != VERSION {
            return None;
        }
        let mut anchor = [0; 32];
        anchor.copy_from_slice(&bytes[24..56]);
        let header = Self {
            generation: get(bytes, 8),
            tip: get(bytes, 16),
            anchor,
            len: get(bytes, 56),
            end: get(bytes, 64),
            data_blocks: get(bytes, 72),
            map_blocks: get(bytes, 80),
            root: Ref::decode(&bytes[ROOT_AT..ROOT_AT + ENTRY_BYTES])?,
        };
        if bytes[ROOT_AT + ENTRY_BYTES..].iter().any(|byte| *byte != 0) {
            return None;
        }
        header.check_geometry().then_some(header)
    }

    fn check_geometry(&self) -> bool {
        if self.len < PAGE || self.len > MAX_IMAGE_BYTES {
            return false;
        }
        let pages = self.len.div_ceil(PAGE);
        if pages > CAPACITY || self.map_blocks == 0 {
            return false;
        }
        let Some(blocks) = self
            .data_blocks
            .checked_add(self.map_blocks)
            .and_then(|blocks| blocks.checked_add(1))
        else {
            return false;
        };
        if blocks.checked_mul(PAGE) != Some(self.end) || self.end > MAX_PACK_BYTES {
            return false;
        }
        let root = self.root;
        root.kind == Kind::Map
            && root.level == ROOT_LEVEL
            && root.index == 0
            && root.generation == self.generation
            && root.block > self.data_blocks
            && root.block < blocks
    }

    pub(super) fn page_count(&self) -> u64 {
        self.len.div_ceil(PAGE)
    }
}

/// Catalog pages covered by one logical length, inside the prototype bound.
pub(super) fn page_count(len: u64) -> Result<u64> {
    if !(PAGE..=MAX_IMAGE_BYTES).contains(&len) {
        return Err(Error::Limit("catalog image is outside the indexed bound"));
    }
    let pages = len.div_ceil(PAGE);
    if pages > CAPACITY {
        return Err(Error::Limit("catalog image exceeds the page map capacity"));
    }
    Ok(pages)
}

pub(super) fn leaf_index(page: u64) -> u64 {
    page / FANOUT
}

pub(super) fn level_one_index(page: u64) -> u64 {
    page / (FANOUT * FANOUT)
}

/// Slot of a level-one node inside the root, and of a leaf inside its parent.
pub(super) fn slot(index: u64) -> usize {
    (index % FANOUT) as usize
}

pub(super) fn hash(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn put(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

fn get(bytes: &[u8], at: usize) -> u64 {
    let mut span = [0; 8];
    span.copy_from_slice(&bytes[at..at + 8]);
    u64::from_le_bytes(span)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(level: u8, index: u64, generation: u64, block: u64) -> Ref {
        Ref::node(level, index, generation, block, [7; 32])
    }

    #[test]
    fn node_round_trips_and_encodes_exactly_one_page() {
        let mut node = Node::empty();
        node.set(0, entry(0, 0, 3, 9));
        node.set(63, entry(0, 63, 3, 10));
        let bytes = node.encode();
        assert_eq!(bytes.len(), PAGE_BYTES);
        assert_eq!(Node::decode(&bytes), Some(node));
        assert!(node.matches_position(1, 0));
    }

    #[test]
    fn position_is_baked_into_every_entry() {
        let mut node = Node::empty();
        node.set(5, entry(0, 5, 1, 2));
        assert!(node.matches_position(1, 0));
        assert!(!node.matches_position(1, 1));
        assert!(!node.matches_position(0, 0));
        let mut stale = Node::empty();
        stale.set(5, entry(0, 4, 1, 2));
        assert!(!stale.matches_position(1, 0));
    }

    #[test]
    fn decode_rejects_unknown_tags_and_non_canonical_holes() {
        let mut bytes = Node::empty().encode();
        bytes[3] = 9;
        assert!(Node::decode(&bytes).is_none());
        let mut bytes = Node::empty().encode();
        bytes[12] = 1;
        assert!(Node::decode(&bytes).is_none());
    }

    #[test]
    fn header_geometry_is_exact() {
        let root = entry(2, 0, 4, 10);
        let mut header = Header {
            generation: 4,
            tip: 11,
            anchor: [1; 32],
            len: 10 * PAGE + 5,
            end: 11 * PAGE,
            data_blocks: 9,
            map_blocks: 1,
            root,
        };
        assert_eq!(Header::decode(&header.encode()), Some(header));
        header.end = 12 * PAGE;
        assert!(Header::decode(&header.encode()).is_none());
        header.end = 11 * PAGE;
        header.root.block = 5;
        assert!(Header::decode(&header.encode()).is_none());
    }

    #[test]
    fn header_geometry_refuses_overflowing_block_counts() {
        for data_blocks in [u64::MAX, u64::MAX / 2] {
            let header = Header {
                generation: 4,
                tip: 11,
                anchor: [1; 32],
                len: PAGE,
                end: 2 * PAGE,
                data_blocks,
                map_blocks: 1,
                root: entry(2, 0, 4, 1),
            };
            assert!(Header::decode(&header.encode()).is_none());
        }
    }

    #[test]
    fn page_count_refuses_images_outside_the_bound() {
        assert!(page_count(0).is_err());
        assert!(page_count(MAX_IMAGE_BYTES + 1).is_err());
        assert_eq!(page_count(PAGE).ok(), Some(1));
        assert_eq!(page_count(PAGE + 1).ok(), Some(2));
    }
}
