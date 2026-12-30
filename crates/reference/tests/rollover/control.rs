//! Fixed-width capped address map control: small fixed slots and a one-byte ordinal.

use super::codec::Ordinal;
use super::directory::Refusal;

pub const CAP_SLOTS: usize = 4;
pub const CAP_ORDINAL_MAX: u128 = 255;
const MAGIC: &[u8; 4] = b"RLCM";
const VERSION: u8 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CappedMap {
    slots: Vec<Option<(u8, u8)>>,
}

impl CappedMap {
    pub fn new() -> Self {
        Self {
            slots: vec![None; CAP_SLOTS],
        }
    }

    pub fn insert(&mut self, segment: Ordinal, path_code: u8) -> Result<(), Refusal> {
        if segment.0 > CAP_ORDINAL_MAX {
            return Err(Refusal::FixedOrdinalAlias);
        }
        let ordinal = segment.0 as u8;
        if self.slots.contains(&Some((ordinal, path_code))) {
            return Err(Refusal::BadOrder);
        }
        let placed = self.slots.iter_mut().find(|slot| slot.is_none());
        match placed {
            Some(slot) => {
                *slot = Some((ordinal, path_code));
                Ok(())
            }
            None => Err(Refusal::FixedCapacityFull),
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(5 + CAP_SLOTS * 3);
        out.extend_from_slice(MAGIC);
        out.push(VERSION);
        for slot in &self.slots {
            match slot {
                Some((ordinal, path_code)) => {
                    out.push(1);
                    out.push(*ordinal);
                    out.push(*path_code);
                }
                None => out.extend_from_slice(&[0, 0, 0]),
            }
        }
        out
    }

    pub fn fixed_bytes() -> usize {
        5 + CAP_SLOTS * 3
    }
}

impl Default for CappedMap {
    fn default() -> Self {
        Self::new()
    }
}
