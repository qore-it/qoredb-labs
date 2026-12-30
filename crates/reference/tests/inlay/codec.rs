//! Reversible ID transform, 64-bit handles, 88 B answers and 512 B pages.
use super::codec as shoal;
pub type Id = [u8; 16];
pub type Result<T> = std::result::Result<T, &'static str>;
pub const FRONT: usize = shoal::FRONT;
pub const PAGE: usize = shoal::SECTOR;
pub const SLOTS: usize = 28;
pub const SLOT: usize = 18;
pub const HEADER: usize = 8;
pub const ANSWER: usize = 88;
pub const SPLIT_AT: u64 = 51;
pub const MAX_OWNER: usize = 56;
pub const MAX_SLICES: usize = 2;
pub const LIMIT: u64 = 256;
pub const MAX_ROUTES: usize = 16;
pub fn permute(id: &Id) -> Id {
    let x = u128::from_be_bytes(*id);
    (x ^ (1u128 << 127) ^ ((x & 3) << 91)).to_be_bytes()
}
pub fn unpermute(id: &Id) -> Id {
    permute(id)
}
pub fn prefix(y: u128, width: u8) -> Result<u64> {
    match width {
        32 => Ok(u64::from((y >> 96) as u32)),
        37 => Ok((y >> 91) as u64),
        _ => Err("prefix width"),
    }
}
pub fn child(y: u128) -> u8 {
    (y.to_be_bytes()[4] >> 3) & 0x1f
}
pub fn remainder(y: u128, width: u8) -> Result<[u8; 12]> {
    let low = match width {
        32 => y & ((1u128 << 96) - 1),
        37 => y & ((1u128 << 91) - 1),
        _ => return Err("prefix width"),
    };
    Ok(low.to_be_bytes()[4..16].try_into().unwrap())
}
pub fn full(prefix: u64, width: u8, rem: &[u8; 12]) -> Result<u128> {
    let mut bytes = [0u8; 16];
    match width {
        32 => {
            need!(prefix <= u64::from(u32::MAX), "prefix width");
            bytes[..4].copy_from_slice(&(prefix as u32).to_be_bytes());
            bytes[4..].copy_from_slice(rem);
            Ok(u128::from_be_bytes(bytes))
        }
        37 => {
            need!(
                prefix < (1u64 << 37) && rem[0] & 0xf8 == 0,
                "wide remainder"
            );
            bytes[4..].copy_from_slice(rem);
            Ok((u128::from(prefix) << 91) | u128::from_be_bytes(bytes))
        }
        _ => Err("prefix width"),
    }
}
pub fn admit_positions(covered: u64, cut: u64, offer: u64) -> Result<u64> {
    let total = cut
        .checked_sub(covered)
        .and_then(|n| n.checked_add(offer))
        .ok_or("position wrap")?;
    if total <= FRONT as u64 {
        Ok(total)
    } else {
        Err("ninth")
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Handle {
    Old { prefix: u32, rank: u32 },
    New { prefix: u64, rank: u32 },
}
impl Handle {
    pub fn encode(self) -> Result<[u8; 8]> {
        let mut out = [0u8; 8];
        match self {
            Self::Old { prefix, rank } => {
                out[..4].copy_from_slice(&prefix.to_be_bytes());
                out[4..].copy_from_slice(&rank.to_be_bytes());
            }
            Self::New { prefix, rank } => {
                need!(prefix < (1u64 << 37) && rank < (1u32 << 27), "wide handle");
                out.copy_from_slice(&(((prefix << 27) | u64::from(rank)).to_be_bytes()));
            }
        }
        Ok(out)
    }
    pub fn decode(raw: &[u8; 8], wide: bool) -> Result<Self> {
        if !wide {
            return Ok(Self::Old {
                prefix: u32::from_be_bytes(raw[..4].try_into().unwrap()),
                rank: u32::from_be_bytes(raw[4..].try_into().unwrap()),
            });
        }
        let value = u64::from_be_bytes(*raw);
        let prefix = value >> 27;
        need!(prefix < (1u64 << 37), "wide handle");
        Ok(Self::New {
            prefix,
            rank: (value & ((1u32 << 27) - 1) as u64) as u32,
        })
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Answer {
    pub scope: u8,
    pub intent: [u8; 32],
    pub origin: [u8; 40],
    pub events: u16,
    pub conflict: [u8; 5],
    pub handle: [u8; 8],
}
impl Answer {
    pub fn from_capsule(capsule: &shoal::Capsule, handle: [u8; 8]) -> Self {
        Self {
            scope: capsule.scope,
            intent: capsule.intent,
            origin: capsule.origin,
            events: capsule.events,
            conflict: capsule.conflict,
            handle,
        }
    }
    pub fn encode(&self) -> [u8; ANSWER] {
        let mut out = [0u8; ANSWER];
        out[0] = self.scope;
        out[1..33].copy_from_slice(&self.intent);
        out[33..73].copy_from_slice(&self.origin);
        out[73..75].copy_from_slice(&self.events.to_le_bytes());
        out[75..80].copy_from_slice(&self.conflict);
        out[80..88].copy_from_slice(&self.handle);
        out
    }
    pub fn decode(raw: &[u8; ANSWER]) -> Result<Self> {
        need!(matches!(raw[0], 1 | 2) && raw[75] <= 2, "bad answer");
        Ok(Self {
            scope: raw[0],
            intent: raw[1..33].try_into().unwrap(),
            origin: raw[33..73].try_into().unwrap(),
            events: u16::from_le_bytes(raw[73..75].try_into().unwrap()),
            conflict: raw[75..80].try_into().unwrap(),
            handle: raw[80..88].try_into().unwrap(),
        })
    }
    pub fn capsule(&self, name: Id, position: u64) -> Result<shoal::Capsule> {
        let cap = shoal::Capsule {
            scope: self.scope,
            name,
            intent: self.intent,
            origin: self.origin,
            position,
            events: self.events,
            conflict: self.conflict,
        };
        need!(
            shoal::Capsule::decode(&cap.encode())? == cap,
            "answer binding"
        );
        Ok(cap)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Entry {
    pub rem: [u8; 12],
    pub ordinal: u64,
}
impl Entry {
    fn encode(self) -> Result<[u8; SLOT]> {
        need!(
            self.ordinal > 0 && self.ordinal < (1u64 << 48),
            "slot ordinal"
        );
        let mut out = [0u8; SLOT];
        out[..12].copy_from_slice(&self.rem);
        out[12..18].copy_from_slice(&self.ordinal.to_le_bytes()[..6]);
        Ok(out)
    }
    fn decode(raw: &[u8; SLOT]) -> Result<Self> {
        let mut ord = [0u8; 8];
        ord[..6].copy_from_slice(&raw[12..18]);
        let ordinal = u64::from_le_bytes(ord);
        need!(ordinal > 0, "slot ordinal");
        Ok(Self {
            rem: raw[..12].try_into().unwrap(),
            ordinal,
        })
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Page {
    pub ordinal: u64,
    pub entries: Vec<Entry>,
}
impl Page {
    pub fn encode(&self) -> Result<[u8; PAGE]> {
        need!(
            self.ordinal > 0 && (1..=SLOTS).contains(&self.entries.len()),
            "page shape"
        );
        let mut out = [0u8; PAGE];
        out[..HEADER].copy_from_slice(&self.ordinal.to_le_bytes());
        for (at, entry) in self.entries.iter().enumerate() {
            let start = HEADER + at * SLOT;
            out[start..start + SLOT].copy_from_slice(&entry.encode()?);
        }
        Ok(out)
    }
    pub fn decode(raw: &[u8; PAGE], expected: u64, used: usize) -> Result<Self> {
        need!(expected > 0 && (1..=SLOTS).contains(&used), "page shape");
        need!(
            u64::from_le_bytes(raw[..HEADER].try_into().unwrap()) == expected,
            "page ordinal"
        );
        need!(
            raw[HEADER + used * SLOT..].iter().all(|&b| b == 0),
            "padding"
        );
        let mut entries = Vec::with_capacity(used);
        for chunk in raw[HEADER..HEADER + used * SLOT].as_chunks::<SLOT>().0 {
            entries.push(Entry::decode(chunk)?);
        }
        Ok(Self {
            ordinal: expected,
            entries,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transform_is_reversible_and_padding_is_canonical() {
        for x in [0, 1, u128::MAX, 1 << 127, u128::MAX - 1] {
            let y = u128::from_be_bytes(permute(&x.to_be_bytes()));
            for w in [32, 37] {
                let z = full(prefix(y, w).unwrap(), w, &remainder(y, w).unwrap()).unwrap();
                assert_eq!(unpermute(&z.to_be_bytes()), x.to_be_bytes());
            }
        }
        let h = Handle::New {
            prefix: (1 << 37) - 1,
            rank: (1 << 27) - 1,
        };
        assert_eq!(Handle::decode(&h.encode().unwrap(), true), Ok(h));
        assert_eq!(
            Handle::New {
                prefix: 1 << 37,
                rank: 0
            }
            .encode(),
            Err("wide handle")
        );
        assert_eq!(
            Handle::New {
                prefix: 0,
                rank: 1 << 27
            }
            .encode(),
            Err("wide handle")
        );
        let last = Entry {
            ordinal: (1 << 48) - 1,
            rem: [0; 12],
        };
        assert_eq!(Entry::decode(&last.encode().unwrap()), Ok(last));
        assert_eq!(
            Entry {
                ordinal: 1 << 48,
                ..last
            }
            .encode(),
            Err("slot ordinal")
        );
        let mut id = [0u8; 16];
        id[0] = 1;
        id[15] = b'6';
        let y = permute(&id);
        assert_eq!(unpermute(&y), id);
        assert_ne!(y, id);
        let page = Page {
            ordinal: 7,
            entries: vec![Entry {
                rem: [3; 12],
                ordinal: 2,
            }],
        };
        let mut raw = page.encode().unwrap();
        assert_eq!(Page::decode(&raw, 7, 1).unwrap(), page);
        raw[HEADER + SLOT] = 1;
        assert_eq!(Page::decode(&raw, 7, 1).err(), Some("padding"));
        assert_eq!(Page::decode(&raw, 7, 2).err(), Some("slot ordinal"));
    }
}
