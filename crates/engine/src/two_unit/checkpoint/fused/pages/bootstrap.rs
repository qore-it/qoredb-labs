//! One-time conversion of the closed flat generation into an indexed pack.

use std::os::unix::fs::FileExt;
use std::path::Path;

use super::map::{self, FANOUT, Header, MAX_GENERATIONS, Node, PAGE, ROOT_LEVEL, Ref};
use super::store::{Pending, pending_path};
use crate::two_unit::checkpoint::disk::{self, Checkpoint};
use crate::two_unit::checkpoint::image::PAGE_BYTES;
use crate::{Error, Result};

/// Converts the flat generation 0 image once, streaming page by page through a
/// distinct pending file. The flat image stays readable until the indexed pack
/// is durable and renamed into place.
pub(super) fn bootstrap(root: &Path, flat: Checkpoint) -> Result<Checkpoint> {
    if flat.generation >= MAX_GENERATIONS {
        return Err(Error::Limit(
            "indexed checkpoint generation is outside the pack bound",
        ));
    }
    let path = disk::checkpoint_path(root, flat.generation);
    let file = disk::regular_file(&path)?;
    let mut head = [0; PAGE_BYTES];
    file.read_exact_at(&mut head, 0)?;
    if map::hash(&head) != flat.header_sha256 {
        return Err(Error::Corrupt("flat checkpoint header digest mismatch"));
    }
    if &head[..4] == map::MAGIC {
        return Err(Error::Invalid("generation is already an indexed pack"));
    }
    if file.metadata()?.len() != flat.len {
        return Err(Error::Corrupt(
            "flat checkpoint is not the length its root records",
        ));
    }
    let pages = map::page_count(flat.len)?;
    let mut out = Pending::create(pending_path(root, flat.generation)).map_err(Error::Io)?;
    let mut frontier = Frontier::new();
    let mut data_blocks = 0;
    let mut page_bytes = Box::new([0; PAGE_BYTES]);
    let mut offset = 0;
    for page in 0..pages {
        let take = (flat.len - offset).min(PAGE) as usize;
        file.read_exact_at(&mut page_bytes[..take], offset)?;
        page_bytes[take..].fill(0);
        let entry = if page_bytes.iter().all(|byte| *byte == 0) {
            Ref::HOLE
        } else {
            let block = out.put(&page_bytes)?;
            data_blocks += 1;
            Ref::data(page, flat.generation, block, map::hash(&page_bytes[..]))
        };
        frontier.push(&mut out, flat.generation, page, entry)?;
        offset += take as u64;
    }
    let root_ref = frontier.finish(&mut out, flat.generation)?;
    let end = out.end();
    if end > map::MAX_PACK_BYTES {
        return Err(Error::Limit(
            "indexed generation pack exceeds the pack bound",
        ));
    }
    let header = Header {
        generation: flat.generation,
        tip: flat.through,
        anchor: flat.anchor,
        len: flat.len,
        end,
        data_blocks,
        map_blocks: frontier.blocks,
        root: root_ref,
    };
    let header_sha256 = out.seal(root, &path, &header.encode())?;
    Ok(Checkpoint {
        generation: flat.generation,
        through: flat.through,
        anchor: flat.anchor,
        len: flat.len,
        header_sha256,
    })
}

/// Streaming map builder: children are always written before their parent.
struct Frontier {
    leaves: Node,
    middle: Node,
    root: Node,
    leaf_slot: usize,
    middle_slot: usize,
    leaf_index: u64,
    middle_index: u64,
    blocks: u64,
}

impl Frontier {
    fn new() -> Self {
        Self {
            leaves: Node::empty(),
            middle: Node::empty(),
            root: Node::empty(),
            leaf_slot: 0,
            middle_slot: 0,
            leaf_index: 0,
            middle_index: 0,
            blocks: 0,
        }
    }

    fn push(&mut self, out: &mut Pending, generation: u64, page: u64, entry: Ref) -> Result<()> {
        debug_assert_eq!(page, self.leaf_index * FANOUT + self.leaf_slot as u64);
        self.leaves.set(self.leaf_slot, entry);
        self.leaf_slot += 1;
        if self.leaf_slot == FANOUT as usize {
            self.flush_leaf(out, generation)?;
        }
        Ok(())
    }

    fn flush_leaf(&mut self, out: &mut Pending, generation: u64) -> Result<()> {
        let node = std::mem::replace(&mut self.leaves, Node::empty());
        let index = self.leaf_index;
        self.leaf_index += 1;
        self.leaf_slot = 0;
        let entry = self.store(out, generation, 0, index, &node)?;
        self.middle.set(self.middle_slot, entry);
        self.middle_slot += 1;
        if self.middle_slot == FANOUT as usize {
            self.flush_middle(out, generation)?;
        }
        Ok(())
    }

    fn flush_middle(&mut self, out: &mut Pending, generation: u64) -> Result<()> {
        let node = std::mem::replace(&mut self.middle, Node::empty());
        let index = self.middle_index;
        self.middle_index += 1;
        self.middle_slot = 0;
        let entry = self.store(out, generation, 1, index, &node)?;
        self.root.set(index as usize, entry);
        Ok(())
    }

    fn store(
        &mut self,
        out: &mut Pending,
        generation: u64,
        level: u8,
        index: u64,
        node: &Node,
    ) -> Result<Ref> {
        if node.is_empty() {
            return Ok(Ref::HOLE);
        }
        let bytes = node.encode();
        let block = out.put(&bytes)?;
        self.blocks += 1;
        Ok(Ref::node(
            level,
            index,
            generation,
            block,
            map::hash(&bytes),
        ))
    }

    fn finish(&mut self, out: &mut Pending, generation: u64) -> Result<Ref> {
        if self.leaf_slot > 0 {
            self.flush_leaf(out, generation)?;
        }
        if self.middle_slot > 0 {
            self.flush_middle(out, generation)?;
        }
        let bytes = self.root.encode();
        let block = out.put(&bytes)?;
        self.blocks += 1;
        Ok(Ref::node(
            ROOT_LEVEL,
            0,
            generation,
            block,
            map::hash(&bytes),
        ))
    }
}
