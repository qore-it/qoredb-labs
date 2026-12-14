//! Version-scoped edit proofs over a pinned measured sequence.
pub mod binding;
mod cover;
pub mod fields;
pub mod oracle;
pub mod plan;
mod seal;
#[cfg(test)]
mod tests;

pub use cover::{Change, Kind, Span};
use cover::{Cover, Node, Part};
pub use seal::Seal;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub at: u32,
    pub remove: u32,
    pub insert: Vec<u8>,
}

pub fn shapes(edits: &[Edit]) -> Result<Vec<Change>, String> {
    edits
        .iter()
        .map(|e| {
            Ok(Change {
                at: e.at,
                remove: e.remove,
                insert: e.insert.len().try_into().map_err(|_| "oversized literal")?,
            })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Item {
    Closed(Seal),
    Bytes(Vec<u8>),
}

pub struct Index {
    page: u32,
    bytes: Vec<u8>,
    nodes: Vec<Seal>,
}

impl Index {
    pub fn build(base: &[u8], page: u32) -> Result<Self, String> {
        let root = Node::root(base.len().try_into().map_err(|_| "large base")?, page)?;
        let mut s = Self {
            page,
            bytes: base.to_vec(),
            nodes: Vec::with_capacity(2 * root.len.div_ceil(page) as usize - 1),
        };
        s.build_node(root);
        Ok(s)
    }

    fn build_node(&mut self, node: Node) -> Seal {
        debug_assert_eq!(self.nodes.len(), node.index);
        if let Some([a, b]) = node.split(self.page) {
            self.nodes.push(Seal {
                len: 0,
                count: 0,
                head: [0; 2],
                tail: [0; 2],
                hash: [0; 32],
            });
            let left = self.build_node(a);
            let parent = left.join(self.build_node(b));
            self.nodes[node.index] = parent;
            parent
        } else {
            let leaf =
                Seal::leaf(&self.bytes[node.start as usize..(node.start + node.len) as usize]);
            self.nodes.push(leaf);
            leaf
        }
    }

    pub fn seal(&self) -> Seal {
        self.nodes[0]
    }

    pub fn prove(&self, edits: &[Edit]) -> Result<Vec<Item>, String> {
        let cover = Cover::new(self.seal().len, self.page, &shapes(edits)?)?;
        Ok(cover
            .frontier
            .iter()
            .map(|&(s, i)| {
                if s.kind == Kind::Open {
                    Item::Bytes(self.bytes[s.start as usize..(s.start + s.len) as usize].to_vec())
                } else {
                    Item::Closed(self.nodes[i])
                }
            })
            .collect())
    }
}

fn rebuild(
    node: Node,
    page: u32,
    cover: &Cover,
    proof: &[Item],
    slot: &mut usize,
) -> Result<Seal, String> {
    let (span, id) = cover.frontier.get(*slot).ok_or("missing evidence")?;
    if *id != node.index {
        let [a, b] = node.split(page).ok_or("misplaced evidence")?;
        return Ok(
            rebuild(a, page, cover, proof, slot)?.join(rebuild(b, page, cover, proof, slot)?)
        );
    }
    let item = &proof[*slot];
    *slot += 1;
    match (span.kind, item) {
        (Kind::Open, Item::Bytes(bytes)) if bytes.len() == node.len as usize => {
            Ok(Seal::leaf(bytes))
        }
        (Kind::Keep | Kind::Drop, Item::Closed(seal)) if seal.valid(node.len) => Ok(*seal),
        _ => Err("incorrect opening or summary".into()),
    }
}

fn compose(parts: &[Part], proof: &[Item], edits: &[Edit]) -> Result<Seal, String> {
    if let [part] = parts {
        return match *part {
            Part::Reuse(slot) => match &proof[slot] {
                Item::Closed(s) => Ok(*s),
                _ => Err("expected reusable node".into()),
            },
            Part::Literal { edit, .. } => Ok(Seal::leaf(&edits[edit].insert)),
            Part::Slice { slot, offset, len } => match &proof[slot] {
                Item::Bytes(b) => Ok(Seal::leaf(&b[offset as usize..(offset + len) as usize])),
                _ => Err("missing split bytes".into()),
            },
        };
    }
    let (a, b) = parts.split_at(parts.len() / 2);
    Ok(compose(a, proof, edits)?.join(compose(b, proof, edits)?))
}

/// The anchor must come from current trusted state, never from the proof.
pub fn verify(
    base_len: u32,
    anchor: Option<Seal>,
    page: u32,
    edits: &[Edit],
    proof: &[Item],
) -> Result<Seal, String> {
    let cover = Cover::new(base_len, page, &shapes(edits)?)?;
    if proof.len() != cover.frontier.len() {
        return Err("wrong proof length".into());
    }
    if !proof.is_empty() {
        let expected = anchor.ok_or("no protected base")?;
        let mut consumed = 0;
        if rebuild(cover.root, page, &cover, proof, &mut consumed)? != expected
            || consumed != proof.len()
        {
            return Err("proof differs from protected base".into());
        }
    }
    let root = compose(&cover.output, proof, edits)?;
    if !root.valid(cover.after) {
        return Err("wrong output measure".into());
    }
    Ok(root)
}

pub fn fixture(name: &str, generation: u64) -> Result<Vec<Edit>, String> {
    let literal = |at: u32, remove: u32, b: u8| Edit {
        at,
        remove,
        insert: vec![b],
    };
    let byte = |i: u32| b"abca"[((generation % 4) as usize + i as usize) % 4];
    Ok(match name {
        "Dot" => vec![literal(4097, 1, byte(0))],
        "Shift" => vec![
            literal(1, 0, byte(0)),
            Edit {
                at: 99999,
                remove: 1,
                insert: vec![],
            },
        ],
        "Scatter" => (0..8)
            .map(|i| literal(17 + 12500 * i, 1, byte(i)))
            .collect(),
        "Block" => vec![Edit {
            at: 4096,
            remove: 4096,
            insert: (0..4096).map(byte).collect(),
        }],
        "Fresh" => vec![Edit {
            at: 0,
            remove: 100000,
            insert: opaque(generation),
        }],
        _ => return Err("unknown splice shape".into()),
    })
}

fn opaque(generation: u64) -> Vec<u8> {
    let mut x = generation ^ 0x8297a1926fb427b7;
    (0..100000)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 23) as u8
        })
        .collect()
}
