//! Scoped names, 104 B capsules and sealed 512 B recent/permanent pages.
pub use super::base::{
    CAPSULE, Capsule, ENTRY as PERM_ENTRY, FRONT, HOT, Id, PAGE as PERM_PAGE, Result, SECTOR,
    SLOTS as PERM_SLOTS, intent_bytes, map_name, shard,
};
use std::collections::BTreeSet;

pub const RECENT_SLOTS: usize = 32;
pub const RECENT_PAGE: usize = SECTOR;

fn valid_name(name: &Id) -> bool {
    matches!(name[0], 1 | 2)
        && name[1..9].iter().all(|&b| b == 0)
        && name[9..16].iter().all(u8::is_ascii_graphic)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecentPage {
    pub names: Vec<Id>,
}

impl RecentPage {
    pub fn new(names: Vec<Id>) -> Result<Self> {
        if names.is_empty() || names.len() > RECENT_SLOTS {
            return Err("recent count");
        }
        let mut seen = BTreeSet::new();
        if names.iter().any(|n| !valid_name(n) || !seen.insert(*n)) {
            return Err("recent names");
        }
        Ok(Self { names })
    }

    pub fn encode(&self) -> [u8; RECENT_PAGE] {
        let mut out = [0u8; RECENT_PAGE];
        for (slot, name) in self.names.iter().enumerate() {
            out[slot * 16..slot * 16 + 16].copy_from_slice(name);
        }
        out
    }

    pub fn decode(raw: &[u8; RECENT_PAGE]) -> Result<Self> {
        let mut names = Vec::new();
        let mut ended = false;
        for slot in 0..RECENT_SLOTS {
            let name: Id = raw[slot * 16..slot * 16 + 16].try_into().unwrap();
            if name.iter().all(|&b| b == 0) {
                ended = true;
                continue;
            }
            if ended || !valid_name(&name) {
                return Err("bad recent slot");
            }
            names.push(name);
        }
        Self::new(names)
    }

    pub fn find(&self, name: &Id) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PermPage {
    pub entries: Vec<(Id, u64)>,
}

impl PermPage {
    pub fn new(entries: Vec<(Id, u64)>) -> Result<Self> {
        if entries.is_empty() || entries.len() > PERM_SLOTS {
            return Err("permanent count");
        }
        let mut seen = BTreeSet::new();
        if entries
            .iter()
            .any(|(n, o)| !valid_name(n) || *o == 0 || !seen.insert(*n))
        {
            return Err("permanent names");
        }
        Ok(Self { entries })
    }

    pub fn encode(&self) -> [u8; PERM_PAGE] {
        let mut out = [0u8; PERM_PAGE];
        out[0] = 2;
        out[1] = self.entries.len() as u8;
        for (slot, (name, ordinal)) in self.entries.iter().enumerate() {
            let at = 8 + slot * PERM_ENTRY;
            out[at..at + 16].copy_from_slice(name);
            out[at + 16..at + 24].copy_from_slice(&ordinal.to_le_bytes());
        }
        out
    }

    pub fn decode(raw: &[u8; PERM_PAGE]) -> Result<Self> {
        if raw[0] != 2 || raw[2..8].iter().any(|&b| b != 0) {
            return Err("bad permanent header");
        }
        let count = usize::from(raw[1]);
        if !(1..=PERM_SLOTS).contains(&count) {
            return Err("permanent count");
        }
        let used = 8 + count * PERM_ENTRY;
        if raw[used..].iter().any(|&b| b != 0) {
            return Err("noncanonical permanent padding");
        }
        let mut entries = Vec::with_capacity(count);
        for chunk in raw[8..used].as_chunks::<PERM_ENTRY>().0 {
            entries.push((
                chunk[..16].try_into().unwrap(),
                u64::from_le_bytes(chunk[16..24].try_into().unwrap()),
            ));
        }
        Self::new(entries)
    }

    pub fn find(&self, name: &Id) -> Option<u64> {
        self.entries
            .iter()
            .find_map(|(n, o)| (n == name).then_some(*o))
    }
}

#[test]
fn permanent_slots_preserve_shoal_ordinals() {
    let entries = (0..4096)
        .map(|i| map_name(&format!("id/{i:04}"), false).unwrap())
        .filter(|name| shard(name) == HOT)
        .take(PERM_SLOTS)
        .zip(1_u64..)
        .collect::<Vec<_>>();
    assert_eq!(entries.len(), PERM_SLOTS);
    let old = super::base::Page::new(HOT, entries.clone())
        .unwrap()
        .encode()
        .unwrap();
    let new = PermPage::new(entries.clone()).unwrap().encode();
    assert_eq!(old[1..], new[1..]);
    let old = super::base::Page::decode(&old).unwrap();
    let new = PermPage::decode(&new).unwrap();
    for (id, position) in entries {
        assert_eq!(old.find(&id), Some(position));
        assert_eq!(new.find(&id), Some(position));
    }
}
