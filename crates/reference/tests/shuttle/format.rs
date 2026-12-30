//! Fixed formats: 16 B names, paired ordinals, 96 B tape and bounded selector.
use super::codec::{Capsule, Id};
use sha2::{Digest, Sha256};

pub type Name = Id;
pub type Result<T> = std::result::Result<T, &'static str>;

pub const B: usize = 8;
pub const D: usize = 2;
pub const NAME: usize = 16;
pub const ORDINAL: usize = 8;
pub const ANSWER: usize = 96;
pub const LEAF_HEADER: usize = 32;
pub const LEAF_NAMES: usize = LEAF_HEADER;
pub const LEAF_ORDS: usize = LEAF_NAMES + B * NAME;
pub const LEAF_NSEALS: usize = LEAF_ORDS + B * ORDINAL;
pub const LEAF_OSEALS: usize = LEAF_NSEALS + B * 32;
pub const LEAF_SIZE: usize = LEAF_OSEALS + B * 32;
pub const MAX_LEAVES: usize = 64;
pub const MAX_POSITIONS: u64 = 1024;
pub const SEAL_GROUP: u64 = 16;
pub const FRONT: usize = 8;
pub const MAX_CHANGES: usize = 16;
pub const MAX_SELECTOR: usize = 8192;
pub const MAX_JOURNAL: usize = 4096;
pub const SELECTOR_MAGIC: &[u8; 8] = b"QSHUTSEL";
pub const LEAF_MAGIC: &[u8; 8] = b"QSHUTL01";

pub fn need(ok: bool, error: &'static str) -> Result<()> {
    if ok { Ok(()) } else { Err(error) }
}

pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

pub fn domain() -> [u8; 32] {
    sha256(b"qoredb-labs/shuttle/domain/v1")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Answer {
    pub name: Name,
    pub scope: u8,
    pub intent: [u8; 32],
    pub origin: [u8; 40],
    pub events: u16,
    pub conflict: [u8; 5],
}

impl Answer {
    pub fn from_capsule(c: &Capsule) -> Result<Self> {
        need(matches!(c.scope, 1 | 2), "answer scope")?;
        need(c.conflict[0] <= 2, "conflict code")?;
        Ok(Self {
            name: c.name,
            scope: c.scope,
            intent: c.intent,
            origin: c.origin,
            events: c.events,
            conflict: c.conflict,
        })
    }

    pub fn encode(self) -> [u8; ANSWER] {
        let mut out = [0u8; ANSWER];
        out[..NAME].copy_from_slice(&self.name);
        let r = &mut out[NAME..];
        r[0] = self.scope;
        r[1..33].copy_from_slice(&self.intent);
        r[33..73].copy_from_slice(&self.origin);
        r[73..75].copy_from_slice(&self.events.to_le_bytes());
        r[75..80].copy_from_slice(&self.conflict);
        out
    }

    pub fn decode(raw: &[u8; ANSWER]) -> Result<Self> {
        let name: Name = raw[..NAME].try_into().unwrap();
        let r = &raw[NAME..];
        need(matches!(r[0], 1 | 2), "tape scope")?;
        need(r[75] <= 2, "tape conflict")?;
        Ok(Self {
            name,
            scope: r[0],
            intent: r[1..33].try_into().unwrap(),
            origin: r[33..73].try_into().unwrap(),
            events: u16::from_le_bytes(r[73..75].try_into().unwrap()),
            conflict: r[75..80].try_into().unwrap(),
        })
    }

    pub fn capsule(self, position: u64) -> Capsule {
        Capsule {
            scope: self.scope,
            name: self.name,
            intent: self.intent,
            origin: self.origin,
            position,
            events: self.events,
            conflict: self.conflict,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Slot {
    pub name: Name,
    pub ordinal: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeafData {
    pub id: u32,
    pub scope: u8,
    pub slots: [Option<Slot>; B],
}

impl LeafData {
    pub fn empty(id: u32, scope: u8) -> Result<Self> {
        need(id != 0 && matches!(scope, 1 | 2), "leaf shape")?;
        Ok(Self {
            id,
            scope,
            slots: [None; B],
        })
    }

    pub fn count(&self) -> usize {
        self.slots.iter().flatten().count()
    }

    pub fn names(&self) -> Result<Vec<Name>> {
        let mut out: Vec<Name> = self.slots.iter().flatten().map(|s| s.name).collect();
        need(!out.is_empty(), "empty leaf")?;
        out.sort_unstable();
        need(out.windows(2).all(|w| w[0] < w[1]), "duplicate leaf name")?;
        Ok(out)
    }

    pub fn cut(&self) -> Result<Name> {
        Ok(*self.names()?.first().ok_or("empty leaf")?)
    }

    pub fn names_digest(&self) -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(b"shuttle-names");
        h.update(self.id.to_le_bytes());
        h.update([self.scope]);
        for i in 0..B {
            match self.slots[i] {
                Some(s) => {
                    h.update(s.name);
                    h.update(name_seal(self.scope, self.id, i as u8, &s.name));
                }
                None => {
                    h.update([0u8; NAME]);
                    h.update([0u8; 32]);
                }
            }
        }
        h.finalize().into()
    }

    pub fn ords_digest(&self) -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(b"shuttle-ords");
        h.update(self.id.to_le_bytes());
        h.update([self.scope]);
        for i in 0..B {
            match self.slots[i] {
                Some(s) => {
                    h.update(s.ordinal.to_le_bytes());
                    h.update(ord_seal(self.scope, self.id, i as u8, &s.name, s.ordinal));
                }
                None => {
                    h.update([0u8; ORDINAL]);
                    h.update([0u8; 32]);
                }
            }
        }
        h.finalize().into()
    }

    pub fn desc(&self) -> Result<Desc> {
        Ok(Desc {
            count: self.count() as u8,
            scope: self.scope,
            cut: self.cut()?,
            id: self.id,
            names: self.names_digest(),
            ords: self.ords_digest(),
        })
    }

    pub fn encode(&self) -> [u8; LEAF_SIZE] {
        let mut out = [0u8; LEAF_SIZE];
        out[..8].copy_from_slice(LEAF_MAGIC);
        out[8] = self.scope;
        out[9..13].copy_from_slice(&self.id.to_le_bytes());
        for (i, slot) in self.slots.iter().enumerate() {
            if let Some(s) = slot {
                let n = LEAF_NAMES + i * NAME;
                out[n..n + NAME].copy_from_slice(&s.name);
                let o = LEAF_ORDS + i * ORDINAL;
                out[o..o + ORDINAL].copy_from_slice(&s.ordinal.to_le_bytes());
                let ns = LEAF_NSEALS + i * 32;
                out[ns..ns + 32].copy_from_slice(&name_seal(self.scope, self.id, i as u8, &s.name));
                let os = LEAF_OSEALS + i * 32;
                out[os..os + 32]
                    .copy_from_slice(&ord_seal(self.scope, self.id, i as u8, &s.name, s.ordinal));
            }
        }
        out
    }
}

pub fn name_seal(scope: u8, id: u32, slot: u8, name: &Name) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"shuttle-name-cell");
    h.update([scope]);
    h.update(id.to_le_bytes());
    h.update([slot]);
    h.update(name);
    h.finalize().into()
}

pub fn ord_seal(scope: u8, id: u32, slot: u8, name: &Name, ordinal: u64) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"shuttle-ord-cell");
    h.update([scope]);
    h.update(id.to_le_bytes());
    h.update([slot]);
    h.update(name);
    h.update(ordinal.to_le_bytes());
    h.finalize().into()
}

pub fn tape_seal(ordinal: u64, record: &[u8; ANSWER]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"shuttle-tape-cell");
    h.update(ordinal.to_le_bytes());
    h.update(record);
    h.finalize().into()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Desc {
    pub scope: u8,
    pub count: u8,
    pub cut: Name,
    pub id: u32,
    pub names: [u8; 32],
    pub ords: [u8; 32],
}

impl Desc {
    const BYTES: usize = 1 + NAME + 4 + 32 + 32 + 1;

    fn encode(&self, out: &mut Vec<u8>) {
        out.push(self.scope);
        out.extend_from_slice(&self.cut);
        out.extend_from_slice(&self.id.to_le_bytes());
        out.extend_from_slice(&self.names);
        out.extend_from_slice(&self.ords);
        out.push(self.count);
    }

    fn decode(raw: &[u8]) -> Result<Self> {
        need(raw.len() == Self::BYTES, "desc width")?;
        Ok(Self {
            scope: raw[0],
            cut: raw[1..1 + NAME].try_into().unwrap(),
            id: u32::from_le_bytes(raw[1 + NAME..5 + NAME].try_into().unwrap()),
            names: raw[5 + NAME..37 + NAME].try_into().unwrap(),
            ords: raw[37 + NAME..69 + NAME].try_into().unwrap(),
            count: raw[Self::BYTES - 1],
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Selector {
    pub domain: [u8; 32],
    pub epoch: u64,
    pub prev: [u8; 32],
    pub through: u64,
    pub reserved: u8,
    pub next_leaf: u32,
    pub leaves: Vec<Desc>,
    pub blocks: Vec<[u8; 32]>,
}

impl Selector {
    pub fn empty() -> Self {
        Self {
            domain: domain(),
            epoch: 0,
            prev: [0; 32],
            through: 0,
            reserved: 0,
            next_leaf: 1,
            leaves: Vec::new(),
            blocks: vec![],
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        self.check()?;
        let mut out = Vec::with_capacity(128 + self.leaves.len() * Desc::BYTES);
        out.extend_from_slice(SELECTOR_MAGIC);
        out.extend_from_slice(&self.domain);
        out.extend_from_slice(&self.epoch.to_le_bytes());
        out.extend_from_slice(&self.prev);
        out.extend_from_slice(&self.through.to_le_bytes());
        out.push(self.reserved);
        out.extend_from_slice(&self.next_leaf.to_le_bytes());
        out.extend_from_slice(&(self.leaves.len() as u16).to_le_bytes());
        for leaf in &self.leaves {
            leaf.encode(&mut out);
        }
        for digest in &self.blocks {
            out.extend_from_slice(digest);
        }
        need(out.len() <= MAX_SELECTOR, "selector cap")?;
        Ok(out)
    }

    pub fn digest(&self) -> Result<[u8; 32]> {
        Ok(sha256(&self.encode()?))
    }

    pub fn decode(raw: &[u8]) -> Result<Self> {
        need(raw.len() <= MAX_SELECTOR, "selector width")?;
        need(
            raw.len() >= 8 + 32 + 8 + 32 + 8 + 1 + 4 + 2,
            "selector short",
        )?;
        need(&raw[..8] == SELECTOR_MAGIC, "selector magic")?;
        let mut at = 8usize;
        let mut take = |n: usize| -> Result<&[u8]> {
            let end = at.checked_add(n).ok_or("selector width")?;
            let out = raw.get(at..end).ok_or("selector width")?;
            at = end;
            Ok(out)
        };
        let domain: [u8; 32] = take(32)?.try_into().unwrap();
        let epoch = u64::from_le_bytes(take(8)?.try_into().unwrap());
        let prev: [u8; 32] = take(32)?.try_into().unwrap();
        let through = u64::from_le_bytes(take(8)?.try_into().unwrap());
        let reserved = take(1)?[0];
        let next_leaf = u32::from_le_bytes(take(4)?.try_into().unwrap());
        let len = usize::from(u16::from_le_bytes(take(2)?.try_into().unwrap()));
        need(len <= MAX_LEAVES, "leaf count")?;
        let mut leaves = Vec::with_capacity(len);
        for _ in 0..len {
            leaves.push(Desc::decode(take(Desc::BYTES)?)?);
        }
        need(through <= MAX_POSITIONS, "through cap")?;
        let mut blocks = vec![];
        for _ in 0..through.div_ceil(SEAL_GROUP) {
            blocks.push(take(32)?.try_into().unwrap());
        }
        need(at == raw.len(), "selector trailing")?;
        let selector = Self {
            domain,
            epoch,
            prev,
            through,
            reserved,
            next_leaf,
            leaves,
            blocks,
        };
        selector.check()?;
        Ok(selector)
    }

    pub fn check(&self) -> Result<()> {
        need(self.domain == domain(), "selector domain")?;
        need(self.through <= MAX_POSITIONS, "through cap")?;
        need(
            self.blocks.len() as u64 == self.through.div_ceil(SEAL_GROUP),
            "seal blocks",
        )?;
        need(
            self.leaves.iter().map(|l| u64::from(l.count)).sum::<u64>() == self.through,
            "member count",
        )?;
        need(
            self.through + u64::from(self.reserved) <= MAX_POSITIONS,
            "reserve cap",
        )?;
        need(self.reserved <= FRONT as u8, "reserve bound")?;
        need(self.leaves.len() <= MAX_LEAVES, "leaf cap")?;
        need(
            self.next_leaf != 0 && self.next_leaf <= MAX_LEAVES as u32 + 1,
            "next leaf",
        )?;
        let max_id = self.leaves.iter().map(|l| l.id).max().unwrap_or(0);
        need(self.next_leaf == max_id + 1, "leaf allocator")?;
        let mut ids = std::collections::BTreeSet::new();
        for leaf in &self.leaves {
            need(
                matches!(leaf.scope, 1 | 2) && (1..=B as u8).contains(&leaf.count),
                "leaf scope",
            )?;
            need(leaf.id != 0 && ids.insert(leaf.id), "leaf id")?;
        }
        for pair in self.leaves.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            need(
                a.scope < b.scope || (a.scope == b.scope && a.cut < b.cut),
                "leaf order",
            )?;
        }
        Ok(())
    }

    pub fn scope_bounds(&self, scope: u8) -> (usize, usize) {
        (
            self.leaves.partition_point(|l| l.scope < scope),
            self.leaves.partition_point(|l| l.scope <= scope),
        )
    }

    pub fn route(&self, scope: u8, name: &Name) -> Option<usize> {
        let (start, end) = self.scope_bounds(scope);
        if start == end {
            return None;
        }
        Some(
            start
                + self.leaves[start..end]
                    .partition_point(|l| l.cut <= *name)
                    .saturating_sub(1),
        )
    }
}
