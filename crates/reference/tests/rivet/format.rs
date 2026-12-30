//! Rivet byte formats: endpoints, membership pages, tape, corrections and selector.
use super::codec::{Capsule, Id};
use sha2::{Digest, Sha256};

pub use super::selector::{Root, admit_positions, tape_span};

pub type Result<T> = std::result::Result<T, &'static str>;

pub const PAGE: usize = 512;
pub const SLOTS: usize = 36;
pub const ENTRY: usize = 14;
pub const TAPE_BYTES: usize = 88;
pub const ANSWER_BYTES: usize = 80;
pub const FRONT: usize = 8;
pub const TAPE_SECTOR: usize = 512;
pub const CORRECTION_BYTES: usize = 512;
pub const CORRECTION_SLOTS: usize = 63;
pub const MAX_PAGES: usize = 128;
pub const MAX_TAPE_SECTORS: usize = 64;
pub const MAX_CORRECTIONS: usize = 8;
pub const MAX_POSITIONS: u64 = 1024;
pub const LINK_BYTES: usize = 40;
pub const ROOT_MAGIC: &[u8; 8] = b"QRIVET01";

pub fn need(ok: bool, error: &'static str) -> Result<()> {
    if ok { Ok(()) } else { Err(error) }
}

pub fn domain() -> [u8; 32] {
    Sha256::digest(b"qoredb-labs/rivet/domain/v1").into()
}

pub fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Link {
    pub file: u32,
    pub digest: [u8; 32],
    pub bytes: u32,
}

impl Link {
    pub fn encode(self) -> [u8; LINK_BYTES] {
        let mut out = [0u8; LINK_BYTES];
        out[..4].copy_from_slice(&self.file.to_le_bytes());
        out[4..36].copy_from_slice(&self.digest);
        out[36..40].copy_from_slice(&self.bytes.to_le_bytes());
        out
    }

    pub fn decode(raw: &[u8]) -> Result<Self> {
        need(raw.len() == LINK_BYTES, "link width")?;
        let link = Self {
            file: u32::from_le_bytes(raw[..4].try_into().unwrap()),
            digest: raw[4..36].try_into().unwrap(),
            bytes: u32::from_le_bytes(raw[36..40].try_into().unwrap()),
        };
        need(link.file != 0 && link.bytes != 0, "bad link")?;
        Ok(link)
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Hash)]
pub struct Endpoint {
    pub scope: u8,
    pub side: u8,
    pub value: u64,
}

impl Endpoint {
    pub fn new(scope: u8, side: u8, value: u64) -> Result<Self> {
        need(matches!(scope, 1 | 2) && side <= 1, "bad endpoint")?;
        Ok(Self { scope, side, value })
    }
}

pub fn halves(name: &Id) -> (u64, u64) {
    (
        u64::from_be_bytes(name[..8].try_into().unwrap()),
        u64::from_be_bytes(name[8..].try_into().unwrap()),
    )
}

pub fn half(name: &Id, side: u8) -> Result<u64> {
    let (left, right) = halves(name);
    match side {
        0 => Ok(left),
        1 => Ok(right),
        _ => Err("bad side"),
    }
}

pub fn make_name(left: u64, right: u64) -> Id {
    let mut out = [0u8; 16];
    out[..8].copy_from_slice(&left.to_be_bytes());
    out[8..].copy_from_slice(&right.to_be_bytes());
    out
}

pub fn endpoint(scope: u8, side: u8, name: &Id) -> Result<Endpoint> {
    Endpoint::new(scope, side, half(name, side)?)
}

pub fn other_endpoint(current: Endpoint, opposite: u64) -> Result<Endpoint> {
    Endpoint::new(current.scope, 1 - current.side, opposite)
}

pub fn opposite_half(name: &Id, side: u8) -> Result<u64> {
    need(side <= 1, "bad side")?;
    half(name, 1 - side)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tape {
    pub scope: u8,
    pub intent: [u8; 32],
    pub origin: [u8; 40],
    pub events: u16,
    pub conflict: [u8; 5],
    pub chosen: u64,
}

impl Tape {
    pub fn from_capsule(capsule: &Capsule, side: u8, chosen: u64) -> Result<Self> {
        need(matches!(capsule.scope, 1 | 2), "tape scope")?;
        need(side <= 1, "tape side")?;
        need(capsule.conflict[0] & 0x80 == 0, "tape conflict high bit")?;
        need(capsule.conflict[0] <= 2, "tape conflict code")?;
        need(chosen == half(&capsule.name, side)?, "tape chosen")?;
        let mut conflict = capsule.conflict;
        conflict[0] |= side << 7;
        Ok(Self {
            scope: capsule.scope,
            intent: capsule.intent,
            origin: capsule.origin,
            events: capsule.events,
            conflict,
            chosen,
        })
    }

    pub fn side(self) -> u8 {
        self.conflict[0] >> 7
    }

    pub fn base_conflict(self) -> [u8; 5] {
        let mut out = self.conflict;
        out[0] &= 0x7f;
        out
    }

    pub fn encode(self) -> [u8; TAPE_BYTES] {
        let mut out = [0u8; TAPE_BYTES];
        out[0] = self.scope;
        out[1..33].copy_from_slice(&self.intent);
        out[33..73].copy_from_slice(&self.origin);
        out[73..75].copy_from_slice(&self.events.to_le_bytes());
        out[75..80].copy_from_slice(&self.conflict);
        out[80..88].copy_from_slice(&self.chosen.to_le_bytes());
        out
    }

    pub fn decode(raw: &[u8; TAPE_BYTES]) -> Result<Self> {
        need(matches!(raw[0], 1 | 2), "tape scope")?;
        let conflict: [u8; 5] = raw[75..80].try_into().unwrap();
        need(
            conflict[0] & 0x7f <= 2 && conflict[0] & 0x7c == 0,
            "tape conflict",
        )?;
        Ok(Self {
            scope: raw[0],
            intent: raw[1..33].try_into().unwrap(),
            origin: raw[33..73].try_into().unwrap(),
            events: u16::from_le_bytes(raw[73..75].try_into().unwrap()),
            conflict,
            chosen: u64::from_le_bytes(raw[80..88].try_into().unwrap()),
        })
    }

    pub fn capsule(self, name: Id, position: u64) -> Capsule {
        Capsule {
            scope: self.scope,
            name,
            intent: self.intent,
            origin: self.origin,
            position,
            events: self.events,
            conflict: self.base_conflict(),
        }
    }

    pub fn intent_hex(self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(64);
        for byte in self.intent {
            out.push(HEX[usize::from(byte >> 4)] as char);
            out.push(HEX[usize::from(byte & 15)] as char);
        }
        out
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Front {
    pub position: u64,
    pub scope: u8,
    pub name: Id,
    pub tape: Tape,
}

impl Front {
    pub fn new(position: u64, scope: u8, name: Id, tape: Tape) -> Result<Self> {
        need(position != 0 && matches!(scope, 1 | 2), "front shape")?;
        need(tape.scope == scope, "front scope")?;
        need(tape.chosen == half(&name, tape.side())?, "front chosen")?;
        Ok(Self {
            position,
            scope,
            name,
            tape,
        })
    }

    pub fn encode(self) -> [u8; 113] {
        let mut out = [0u8; 113];
        out[..8].copy_from_slice(&self.position.to_le_bytes());
        out[8] = self.scope;
        out[9..25].copy_from_slice(&self.name);
        out[25..113].copy_from_slice(&self.tape.encode());
        out
    }

    pub fn decode(raw: &[u8]) -> Result<Self> {
        need(raw.len() == 113, "front width")?;
        let tape = Tape::decode(raw[25..113].try_into().unwrap())?;
        Self::new(
            u64::from_le_bytes(raw[..8].try_into().unwrap()),
            raw[8],
            raw[9..25].try_into().unwrap(),
            tape,
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Entry {
    pub opposite: u64,
    pub ordinal: u64,
}

impl Entry {
    pub fn new(opposite: u64, ordinal: u64) -> Result<Self> {
        need(ordinal != 0 && ordinal < (1u64 << 48), "entry ordinal")?;
        Ok(Self { opposite, ordinal })
    }

    pub fn encode(self) -> [u8; ENTRY] {
        let mut out = [0u8; ENTRY];
        out[..8].copy_from_slice(&self.opposite.to_le_bytes());
        out[8..14].copy_from_slice(&self.ordinal.to_le_bytes()[..6]);
        out
    }

    pub fn decode(raw: &[u8]) -> Result<Self> {
        need(raw.len() == ENTRY, "entry width")?;
        let mut ord = [0u8; 8];
        ord[..6].copy_from_slice(&raw[8..14]);
        Self::new(
            u64::from_le_bytes(raw[..8].try_into().unwrap()),
            u64::from_le_bytes(ord),
        )
    }
}

pub fn encode_page(token: u64, entries: &[Entry]) -> Result<[u8; PAGE]> {
    need(
        token != 0 && !entries.is_empty() && entries.len() <= SLOTS,
        "page shape",
    )?;
    let mut sorted = entries.to_vec();
    sorted.sort_by_key(|entry| entry.ordinal);
    for window in sorted.windows(2) {
        need(window[0].ordinal != window[1].ordinal, "duplicate ordinal")?;
    }
    let mut opposites: Vec<u64> = sorted.iter().map(|entry| entry.opposite).collect();
    opposites.sort_unstable();
    opposites.dedup();
    need(opposites.len() == sorted.len(), "duplicate opposite")?;
    let mut out = [0u8; PAGE];
    out[..8].copy_from_slice(&token.to_le_bytes());
    for (at, entry) in sorted.iter().enumerate() {
        let start = 8 + at * ENTRY;
        out[start..start + ENTRY].copy_from_slice(&entry.encode());
    }
    Ok(out)
}

pub fn decode_page(raw: &[u8; PAGE], token: u64, count: u8) -> Result<Vec<Entry>> {
    need(token != 0 && raw[..8] == token.to_le_bytes(), "page token")?;
    let count = usize::from(count);
    need((1..=SLOTS).contains(&count), "page count")?;
    let used = 8 + count * ENTRY;
    need(raw[used..].iter().all(|&b| b == 0), "page padding")?;
    let mut entries = Vec::with_capacity(count);
    for chunk in raw[8..used].as_chunks::<ENTRY>().0 {
        entries.push(Entry::decode(chunk)?);
    }
    for window in entries.windows(2) {
        need(window[0].ordinal < window[1].ordinal, "page order")?;
    }
    let mut opposites: Vec<u64> = entries.iter().map(|e| e.opposite).collect();
    opposites.sort_unstable();
    opposites.dedup();
    need(opposites.len() == entries.len(), "page duplicate")?;
    Ok(entries)
}

pub fn page_token(owner: Endpoint, entries: &[Entry]) -> Result<u64> {
    let mut h = Sha256::new();
    h.update(b"qoredb-labs/rivet/page/v1");
    h.update([owner.scope, owner.side]);
    h.update(owner.value.to_le_bytes());
    let mut ordered = entries.to_vec();
    ordered.sort_by_key(|entry| entry.ordinal);
    for entry in ordered {
        h.update(entry.encode());
    }
    let word = u64::from_be_bytes(h.finalize()[..8].try_into().unwrap());
    need(word != 0, "zero token")?;
    Ok(word)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PageDesc {
    pub owner: Endpoint,
    pub token: u64,
    pub count: u8,
    pub link: Link,
}

impl PageDesc {
    pub fn new(owner: Endpoint, token: u64, count: u8, link: Link) -> Result<Self> {
        need(
            token != 0 && (1..=SLOTS as u8).contains(&count) && link.bytes == PAGE as u32,
            "page desc",
        )?;
        Ok(Self {
            owner,
            token,
            count,
            link,
        })
    }

    pub fn encode(self) -> [u8; 60] {
        let mut out = [0u8; 60];
        out[0] = self.owner.scope;
        out[1] = self.owner.side;
        out[2..10].copy_from_slice(&self.owner.value.to_le_bytes());
        out[10..18].copy_from_slice(&self.token.to_le_bytes());
        out[18] = self.count;
        out[19..59].copy_from_slice(&self.link.encode());
        out
    }

    pub fn decode(raw: &[u8]) -> Result<Self> {
        need(raw.len() == 60 && raw[59] == 0, "page desc width")?;
        let owner = Endpoint::new(
            raw[0],
            raw[1],
            u64::from_le_bytes(raw[2..10].try_into().unwrap()),
        )?;
        Self::new(
            owner,
            u64::from_le_bytes(raw[10..18].try_into().unwrap()),
            raw[18],
            Link::decode(&raw[19..59])?,
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CorrectionDesc {
    pub sector: u64,
    pub link: Link,
}

impl CorrectionDesc {
    pub fn new(sector: u64, link: Link) -> Result<Self> {
        need(link.bytes == CORRECTION_BYTES as u32, "correction link")?;
        Ok(Self { sector, link })
    }

    pub fn encode(self) -> [u8; 48] {
        let mut out = [0u8; 48];
        out[..8].copy_from_slice(&self.sector.to_le_bytes());
        out[8..48].copy_from_slice(&self.link.encode());
        out
    }

    pub fn decode(raw: &[u8]) -> Result<Self> {
        need(raw.len() == 48, "correction desc width")?;
        Self::new(
            u64::from_le_bytes(raw[..8].try_into().unwrap()),
            Link::decode(&raw[8..48])?,
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Correction {
    pub mask: u64,
    pub halves: [u64; CORRECTION_SLOTS],
}

impl Correction {
    pub fn empty() -> Self {
        Self {
            mask: 0,
            halves: [0; CORRECTION_SLOTS],
        }
    }

    pub fn decode(raw: &[u8; CORRECTION_BYTES]) -> Result<Self> {
        let mask = u64::from_le_bytes(raw[..8].try_into().unwrap());
        need(mask & (1u64 << 63) == 0, "correction high bit")?;
        let mut halves = [0u64; CORRECTION_SLOTS];
        for (slot, half) in halves.iter_mut().enumerate() {
            let start = 8 + slot * 8;
            *half = u64::from_le_bytes(raw[start..start + 8].try_into().unwrap());
            if mask & (1u64 << slot) == 0 {
                need(*half == 0, "correction absent half")?;
            }
        }
        Ok(Self { mask, halves })
    }

    pub fn encode(self) -> [u8; CORRECTION_BYTES] {
        let mut out = [0u8; CORRECTION_BYTES];
        out[..8].copy_from_slice(&(self.mask & !(1u64 << 63)).to_le_bytes());
        for (slot, half) in self.halves.iter().enumerate() {
            let start = 8 + slot * 8;
            out[start..start + 8].copy_from_slice(&half.to_le_bytes());
        }
        out
    }

    pub fn present(&self, slot: usize) -> bool {
        slot < CORRECTION_SLOTS && (self.mask & (1u64 << slot)) != 0
    }

    pub fn set(&mut self, slot: usize, half: u64) -> Result<()> {
        need(
            slot < CORRECTION_SLOTS && !self.present(slot),
            "correction slot",
        )?;
        self.mask |= 1u64 << slot;
        self.halves[slot] = half;
        Ok(())
    }
}

pub fn correction_address(position: u64) -> Result<(u64, usize)> {
    need(position != 0, "zero position")?;
    let zero = position - 1;
    Ok((
        zero / CORRECTION_SLOTS as u64,
        (zero % CORRECTION_SLOTS as u64) as usize,
    ))
}
