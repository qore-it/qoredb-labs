//! Bobbin 88 B capsules, 104/96 B controls, pages and sealed tape sectors.
use super::base::{self, Id, Page, SLOTS};
pub use super::base::{Capsule, HOT, intent_bytes, map_name, shard};

pub type Result<T> = std::result::Result<T, &'static str>;

pub const SHARDS: usize = base::SHARDS;
pub const SLOTS_PER_PAGE: usize = SLOTS;
pub const PAGE_BYTES: usize = base::PAGE;
pub const CAPSULE_BYTES: usize = 88;
pub const CONTROL_BYTES: usize = base::CAPSULE;
pub const IMPLICIT_BYTES: usize = base::CAPSULE - 8;
pub const FRONT: usize = base::FRONT;
pub const TAPE_SECTOR: usize = base::SECTOR;
pub const MAX_REGION_MEMBERS: usize = 64;
pub const MAX_PAGES: usize = 4;
pub const MAX_TOTAL: u64 = (SHARDS * MAX_REGION_MEMBERS) as u64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BobbinCapsule {
    pub scope: u8,
    pub intent: [u8; 32],
    pub origin: [u8; 40],
    pub events: u16,
    pub conflict: [u8; 5],
    pub region: u32,
    pub slot: u32,
}

impl BobbinCapsule {
    pub fn from_control(cap: &base::Capsule, region: usize, slot: u32) -> Self {
        Self {
            scope: cap.scope,
            intent: cap.intent,
            origin: cap.origin,
            events: cap.events,
            conflict: cap.conflict,
            region: region as u32,
            slot,
        }
    }

    pub fn encode(self) -> [u8; CAPSULE_BYTES] {
        let mut out = [0u8; CAPSULE_BYTES];
        out[0] = self.scope;
        out[1..33].copy_from_slice(&self.intent);
        out[33..73].copy_from_slice(&self.origin);
        out[73..75].copy_from_slice(&self.events.to_le_bytes());
        out[75..80].copy_from_slice(&self.conflict);
        out[80..84].copy_from_slice(&self.region.to_le_bytes());
        out[84..88].copy_from_slice(&self.slot.to_le_bytes());
        out
    }

    pub fn decode(raw: &[u8; CAPSULE_BYTES]) -> Result<Self> {
        if !matches!(raw[0], 1 | 2) || raw[75] > 2 {
            return Err("bad capsule");
        }
        let cap = Self {
            scope: raw[0],
            intent: raw[1..33].try_into().unwrap(),
            origin: raw[33..73].try_into().unwrap(),
            events: u16::from_le_bytes(raw[73..75].try_into().unwrap()),
            conflict: raw[75..80].try_into().unwrap(),
            region: u32::from_le_bytes(raw[80..84].try_into().unwrap()),
            slot: u32::from_le_bytes(raw[84..88].try_into().unwrap()),
        };
        if cap.region as usize >= SHARDS || cap.slot as usize >= MAX_REGION_MEMBERS {
            return Err("capsule handle");
        }
        Ok(cap)
    }

    pub fn intent_hex(&self) -> String {
        old_intent_hex(&self.intent)
    }

    pub fn to_control(self, name: Id, position: u64) -> base::Capsule {
        base::Capsule {
            scope: self.scope,
            name,
            intent: self.intent,
            origin: self.origin,
            position,
            events: self.events,
            conflict: self.conflict,
        }
    }
}

fn old_intent_hex(intent: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in intent {
        out.push(HEX[usize::from(byte >> 4)] as char);
        out.push(HEX[usize::from(byte & 15)] as char);
    }
    out
}

/// 96 B implicit-position control: keeps the name, drops the 8 B position.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Implicit96 {
    pub scope: u8,
    pub name: Id,
    pub intent: [u8; 32],
    pub origin: [u8; 40],
    pub events: u16,
    pub conflict: [u8; 5],
}

impl Implicit96 {
    pub fn from_control(cap: &base::Capsule) -> Self {
        Self {
            scope: cap.scope,
            name: cap.name,
            intent: cap.intent,
            origin: cap.origin,
            events: cap.events,
            conflict: cap.conflict,
        }
    }

    pub fn to_control(self, position: u64) -> base::Capsule {
        base::Capsule {
            scope: self.scope,
            name: self.name,
            intent: self.intent,
            origin: self.origin,
            position,
            events: self.events,
            conflict: self.conflict,
        }
    }

    pub fn encode(self) -> [u8; IMPLICIT_BYTES] {
        let mut out = [0u8; IMPLICIT_BYTES];
        out[0] = self.scope;
        out[1..17].copy_from_slice(&self.name);
        out[17..49].copy_from_slice(&self.intent);
        out[49..89].copy_from_slice(&self.origin);
        out[89..91].copy_from_slice(&self.events.to_le_bytes());
        out[91..96].copy_from_slice(&self.conflict);
        out
    }

    pub fn decode(raw: &[u8; IMPLICIT_BYTES]) -> Result<Self> {
        check_name(raw[0], raw[1..17].try_into().unwrap())?;
        if raw[91] > 2 {
            return Err("bad implicit capsule");
        }
        Ok(Self {
            scope: raw[0],
            name: raw[1..17].try_into().unwrap(),
            intent: raw[17..49].try_into().unwrap(),
            origin: raw[49..89].try_into().unwrap(),
            events: u16::from_le_bytes(raw[89..91].try_into().unwrap()),
            conflict: raw[91..96].try_into().unwrap(),
        })
    }
}

fn check_name(scope: u8, name: Id) -> Result<()> {
    if !matches!(scope, 1 | 2)
        || name[0] != scope
        || !name[1..9].iter().all(|&b| b == 0)
        || !name[9..16]
            .iter()
            .all(|&b| b.is_ascii_graphic() || b == b'/')
    {
        return Err("bad name");
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Front {
    pub name: Id,
    pub capsule: BobbinCapsule,
}

impl Front {
    pub fn encode(self) -> [u8; 104] {
        let mut out = [0u8; 104];
        out[..16].copy_from_slice(&self.name);
        out[16..].copy_from_slice(&self.capsule.encode());
        out
    }

    pub fn decode(raw: &[u8; 104]) -> Result<Self> {
        let name: Id = raw[..16].try_into().unwrap();
        let capsule = BobbinCapsule::decode(raw[16..].try_into().unwrap())?;
        check_name(capsule.scope, name)?;
        if capsule.region as usize != base::shard(&name) {
            return Err("front region");
        }
        Ok(Self { name, capsule })
    }
}

pub fn check_control(cap: &base::Capsule) -> Result<()> {
    check_name(cap.scope, cap.name)?;
    if cap.position == 0 || cap.conflict[0] > 2 {
        return Err("bad control capsule");
    }
    Ok(())
}

pub fn page_for(entries: &[(Id, u64)], region: usize) -> Result<[u8; PAGE_BYTES]> {
    Page::new(region, entries.to_vec())?.encode()
}

pub fn decode_page(raw: &[u8; PAGE_BYTES], region: usize) -> Result<Vec<(Id, u64)>> {
    let page = Page::decode(raw)?;
    if usize::from(page.shard) != region {
        return Err("wrong region page");
    }
    Ok(page.entries)
}

pub fn span(position: u64) -> Result<std::ops::Range<usize>> {
    let end = usize::try_from(position)
        .ok()
        .and_then(|n| n.checked_mul(CAPSULE_BYTES))
        .ok_or("tape overflow")?;
    if end > 4usize.pow(u32::from(super::root::TAPE_HEIGHT)) * TAPE_SECTOR {
        return Err("tape overflow");
    }
    Ok(end.checked_sub(CAPSULE_BYTES).ok_or("zero position")?..end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_widths_reconstruct() {
        let name = base::map_name("rq/0036", false).unwrap();
        let cap = base::Capsule {
            scope: 1,
            name,
            intent: [7; 32],
            origin: [9; 40],
            position: 52,
            events: 3,
            conflict: [0; 5],
        };
        let implicit = Implicit96::from_control(&cap);
        assert_eq!(implicit.encode().len(), 96);
        assert_eq!(Implicit96::decode(&implicit.encode()).unwrap(), implicit);
        let region = base::shard(&name);
        let bobbin = BobbinCapsule::from_control(&cap, region, 7);
        assert_eq!(bobbin.encode().len(), 88);
        assert_eq!(BobbinCapsule::decode(&bobbin.encode()).unwrap(), bobbin);
        assert_eq!(bobbin.to_control(name, 52), cap);
        assert_eq!(implicit.to_control(52), cap);
    }
}
