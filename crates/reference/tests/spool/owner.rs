//! Merkle-authenticated owner files, header and projection offsets.
use super::format::{
    B, DESC, HEADER, Leaf, MAGIC, MAX_LEAVES, Owner, Result, Suffix, TILE_SLOTS, decode_tile,
    encode_tile, lines_for, need, tile_bytes,
};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Header {
    pub scope: u8,
    pub high: u32,
    pub width: u8,
    pub leaf_count: u16,
    pub next_leaf: u16,
    pub generation: u64,
}

impl Header {
    pub fn encode(self) -> [u8; HEADER] {
        let mut out = [0u8; HEADER];
        out[..8].copy_from_slice(MAGIC);
        out[8] = self.scope;
        out[9..13].copy_from_slice(&self.high.to_be_bytes());
        out[13] = self.width;
        out[14..16].copy_from_slice(&self.leaf_count.to_le_bytes());
        out[16..18].copy_from_slice(&self.next_leaf.to_le_bytes());
        out[18..26].copy_from_slice(&self.generation.to_le_bytes());
        out
    }
    pub fn decode(raw: &[u8; HEADER]) -> Result<Self> {
        need(&raw[..8] == MAGIC, "owner-magic")?;
        need(raw[26..].iter().all(|&b| b == 0), "owner-reserved")?;
        let header = Self {
            scope: raw[8],
            high: u32::from_be_bytes(raw[9..13].try_into().unwrap()),
            width: raw[13],
            leaf_count: u16::from_le_bytes(raw[14..16].try_into().unwrap()),
            next_leaf: u16::from_le_bytes(raw[16..18].try_into().unwrap()),
            generation: u64::from_le_bytes(raw[18..26].try_into().unwrap()),
        };
        need(
            matches!(header.scope, 1 | 2) && header.width <= 1,
            "owner-header",
        )?;
        need(
            (1..=MAX_LEAVES as u16).contains(&header.leaf_count),
            "owner-leaves",
        )?;
        need(header.generation != 0, "owner-generation")?;
        Ok(header)
    }
}

#[derive(Clone, Debug)]
pub struct OwnerFile {
    pub raw: Vec<u8>,
    pub root: [u8; 32],
    pub chunks: u32,
}

pub fn owner_data_chunks(leaf_count: usize, width: u8) -> usize {
    HEADER / 8 + leaf_count * (DESC / 8) + leaf_count * 2 * lines_for(width)
}

pub fn owner_file_len(chunks: u32) -> u64 {
    72 * u64::from(chunks) - 32
}

pub fn owner_chunks(leaf_count: usize, width: u8) -> u32 {
    (owner_data_chunks(leaf_count, width) as u32).next_power_of_two()
}

pub fn header_chunk_count(leaf_count: usize) -> usize {
    HEADER / 8 + leaf_count * (DESC / 8)
}

pub fn leaf_data_chunk(
    leaf_count: usize,
    width: u8,
    leaf: usize,
    tile: usize,
    line: usize,
) -> usize {
    header_chunk_count(leaf_count) + leaf * 2 * lines_for(width) + tile * lines_for(width) + line
}

pub fn chunk_hash(chunk: &[u8; 8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"spool-line");
    h.update(chunk);
    h.finalize().into()
}

pub fn node_hash(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"spool-node");
    h.update(left);
    h.update(right);
    h.finalize().into()
}

pub fn log_chunks(chunks: u32) -> u32 {
    chunks.trailing_zeros()
}

pub fn node_offset(chunks: u32, level: u32, index: u32) -> u64 {
    let p = u64::from(chunks);
    let base = p * 8;
    if level == 0 {
        base + u64::from(index) * 32
    } else {
        let before = p - (p >> (level - 1));
        base + p * 32 + (before + u64::from(index)) * 32
    }
}

pub(super) fn build_tree(data: &[u8], chunks: u32) -> (Vec<u8>, [u8; 32]) {
    let p = chunks as usize;
    let mut level: Vec<[u8; 32]> = (0..p)
        .map(|i| chunk_hash(data[i * 8..(i + 1) * 8].try_into().unwrap()))
        .collect();
    let mut tree = Vec::with_capacity((2 * p - 1) * 32);
    for node in &level {
        tree.extend_from_slice(node);
    }
    while level.len() > 1 {
        let mut next = Vec::with_capacity(level.len() / 2);
        for pair in level.as_chunks::<2>().0 {
            next.push(node_hash(&pair[0], &pair[1]));
        }
        for node in &next {
            tree.extend_from_slice(node);
        }
        level = next;
    }
    (tree, level[0])
}

pub fn encode_owner(owner: &Owner) -> Result<OwnerFile> {
    owner.validate()?;
    let header = Header {
        scope: owner.scope,
        high: owner.high,
        width: owner.width,
        leaf_count: owner.leaves.len() as u16,
        next_leaf: owner.next_leaf,
        generation: owner.generation,
    };
    let mut data = Vec::new();
    data.extend_from_slice(&header.encode());
    for leaf in &owner.leaves {
        data.extend_from_slice(&leaf.id.to_le_bytes());
        data.push(leaf.mask());
        data.push(0);
        data.extend_from_slice(&leaf.cut()?);
    }
    for leaf in &owner.leaves {
        for tile in 0..2 {
            let mut slots = [None; TILE_SLOTS];
            slots.copy_from_slice(&leaf.slots[tile * TILE_SLOTS..(tile + 1) * TILE_SLOTS]);
            data.extend_from_slice(&encode_tile(owner.width, &slots));
        }
    }
    let chunks = (data.len() / 8) as u32;
    need(
        chunks == owner_data_chunks(owner.leaves.len(), owner.width) as u32,
        "owner shape",
    )?;
    let p = chunks.next_power_of_two();
    data.resize(p as usize * 8, 0);
    let (tree, root) = build_tree(&data, p);
    data.extend_from_slice(&tree);
    Ok(OwnerFile {
        raw: data,
        root,
        chunks: p,
    })
}

pub fn decode_owner_file(raw: &[u8], root: &[u8; 32], chunks: u32) -> Result<Owner> {
    let len = raw.len() as u64;
    need(
        chunks.is_power_of_two()
            && chunks >= owner_chunks(1, 0)
            && chunks <= owner_chunks(MAX_LEAVES, 1)
            && owner_file_len(chunks) == len,
        "owner-size",
    )?;
    let p = chunks as usize;
    let data = &raw[..p * 8];
    let (tree, actual_root) = build_tree(data, chunks);
    need(actual_root == *root, "owner-root")?;
    need(raw[p * 8..] == tree, "owner-tree")?;
    let header = Header::decode(data[..HEADER].try_into().unwrap())?;
    let leaf_count = usize::from(header.leaf_count);
    need(
        chunks == owner_chunks(leaf_count, header.width),
        "owner-shape",
    )?;
    let data_len = owner_data_chunks(leaf_count, header.width) * 8;
    need(data_len <= data.len(), "owner-shape")?;
    need(data[data_len..].iter().all(|&b| b == 0), "owner-padding")?;
    let data_start = HEADER + leaf_count * DESC;
    let mut leaves = Vec::with_capacity(leaf_count);
    let mut at = HEADER;
    for idx in 0..leaf_count {
        let desc = &data[at..at + DESC];
        at += DESC;
        let id = u16::from_le_bytes(desc[..2].try_into().unwrap());
        let mask = desc[2];
        need(desc[3] == 0 && mask != 0, "desc-reserved")?;
        let cut: Suffix = desc[4..16].try_into().unwrap();
        let mut slots = [None; B];
        let base = data_start + idx * 2 * tile_bytes(header.width);
        for tile in 0..2 {
            let start = base + tile * tile_bytes(header.width);
            let raw_tile = &data[start..start + tile_bytes(header.width)];
            let local = decode_tile(header.width, raw_tile, (mask >> (tile * 4)) & 0xf)?;
            for i in 0..TILE_SLOTS {
                slots[tile * TILE_SLOTS + i] = local[i];
            }
        }
        let leaf = Leaf { id, slots };
        need(leaf.cut()? == cut, "cut-mismatch")?;
        need(leaf.mask() == mask, "mask-mismatch")?;
        leaves.push(leaf);
    }
    let owner = Owner {
        scope: header.scope,
        high: header.high,
        width: header.width,
        generation: header.generation,
        next_leaf: header.next_leaf,
        leaves,
    };
    owner.validate()?;
    Ok(owner)
}
