//! Test-only pack boundaries. The cache belongs to one Session, not the engine.
use super::{
    Decision, Encoding, Error, Placement, Result, add,
    catalog::{Changes, Index, Session},
    packs::Address,
};
use std::collections::BTreeMap;
use std::ops::Range;

mod faults;
pub(super) mod loss;
pub(super) mod oracle;

const LIMIT: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Policy {
    #[default]
    Off,
    Triple,
    OneTwo,
    TwoOne,
    Singles,
}

impl Policy {
    pub(super) fn widths(self) -> &'static [usize] {
        match self {
            Self::Off | Self::Triple => &[3],
            Self::OneTwo => &[1, 2],
            Self::TwoOne => &[2, 1],
            Self::Singles => &[1, 1, 1],
        }
    }
}

#[derive(Default)]
pub(super) struct Cache {
    bytes: u64,
    packs: BTreeMap<u64, (Address, Vec<Decision>)>,
}

#[derive(Default)]
pub(super) struct Trace {
    pub lookups: Vec<(u64, Range<usize>)>,
    pub hits: u64,
    pub bypass: u64,
    pub peak: u64,
}

impl Session<'_> {
    pub(super) fn shared_decision(&mut self, address: &Address, position: u64) -> Result<Decision> {
        let first = address.info.first;
        let index = (position - first) as usize;
        if let Some((selected, rows)) = self.verified.packs.get(&first) {
            if selected != address {
                return Err(Error::Corrupt("changed pack within selection"));
            }
            if let Some(c) = &mut self.disk.capture {
                c.skein.hits += 1;
            }
            return Ok(rows[index].clone());
        }
        let mut rows = self.load(address)?;
        let size = address.info.bytes_per_copy;
        if size > LIMIT - self.verified.bytes {
            if let Some(c) = &mut self.disk.capture {
                c.skein.bypass += 1;
            }
            return Ok(rows.swap_remove(index));
        }
        let reply = rows[index].clone();
        self.verified.bytes += size;
        self.verified.packs.insert(first, (address.clone(), rows));
        if let Some(c) = &mut self.disk.capture {
            c.skein.peak = self.verified.bytes;
        }
        Ok(reply)
    }

    pub(super) fn stage_parts(&mut self, rows: &[Decision]) -> Result<()> {
        let mut edits = Changes::new();
        let mut begin = 0;
        for &n in self.disk.skein.widths() {
            let group = &rows[begin..begin + n];
            let address = self.stage_pack(group, Placement::Hot, Encoding::Json)?;
            let key = address.info.first.to_be_bytes().to_vec();
            if edits.insert(key, serde_json::to_vec(&address)?).is_some() {
                return Err(Error::Corrupt("overlapping split packs"));
            }
            begin += n;
        }
        assert_eq!(rows.len(), begin);
        self.head.packs = add(self.head.packs, edits.len() as u64)?;
        self.apply(Index::Order, &edits)
    }
}
