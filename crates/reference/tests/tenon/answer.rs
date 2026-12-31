//! Shared ordered answers, independent of the current membership representation.
use crate::codec::Capsule;
use sha2::{Digest, Sha256};

pub type Result<T> = std::result::Result<T, &'static str>;
pub type Name = [u8; 16];
pub const ANSWER: usize = 96;

pub fn need(ok: bool, error: &'static str) -> Result<()> {
    if ok { Ok(()) } else { Err(error) }
}

pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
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
        need(matches!(c.scope, 1 | 2), "scope")?;
        need(c.conflict[0] <= 2, "conflict")?;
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
        out[..16].copy_from_slice(&self.name);
        let r = &mut out[16..];
        r[0] = self.scope;
        r[1..33].copy_from_slice(&self.intent);
        r[33..73].copy_from_slice(&self.origin);
        r[73..75].copy_from_slice(&self.events.to_le_bytes());
        r[75..80].copy_from_slice(&self.conflict);
        out
    }
    pub fn decode(raw: &[u8; ANSWER]) -> Result<Self> {
        let name: Name = raw[..16].try_into().unwrap();
        let r = &raw[16..];
        need(matches!(r[0], 1 | 2), "tape-scope")?;
        need(r[75] <= 2, "tape-conflict")?;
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

pub fn tape_seal(ordinal: u64, record: &[u8; ANSWER]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"tenon-tape-cell");
    h.update(ordinal.to_le_bytes());
    h.update(record);
    h.finalize().into()
}
