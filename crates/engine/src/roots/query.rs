//! Pinned serving reads and the private one-child fork.

mod fork;
mod read;

pub use fork::Fork;

use std::collections::BTreeMap;

use super::*;

/// The chain seed: every commitment extends the domain identity itself.
fn genesis(domain: &str) -> String {
    domain.to_owned()
}

/// Effective reads bound by the requested time; latest reads bound by slot.
fn viable(version: &Version, exact: u8, through: u8, effective: Option<i64>) -> Result<bool> {
    if version.slot == 0 || version.slot > exact {
        return Err(Failure::Corrupt);
    }
    if version.slot > through {
        return Ok(false);
    }
    Ok(effective.is_none_or(|at| version.time <= at))
}

fn nearer(candidate: &Version, current: &Version, effective: Option<i64>) -> bool {
    match effective {
        Some(_) => {
            (candidate.time, candidate.slot, candidate.ordinal)
                > (current.time, current.slot, current.ordinal)
        }
        None => (candidate.slot, candidate.ordinal) > (current.slot, current.ordinal),
    }
}

fn select(
    versions: &[Version],
    exact: u8,
    through: u8,
    effective: Option<i64>,
) -> Result<Option<Version>> {
    let mut best: Option<Version> = None;
    for version in versions {
        if !viable(version, exact, through, effective)? {
            continue;
        }
        if best.is_none_or(|old| nearer(version, &old, effective)) {
            best = Some(*version);
        }
    }
    Ok(best)
}

fn tokens(text: &str, term: &str) -> u16 {
    u16::try_from(
        text.split_whitespace()
            .filter(|token| *token == term)
            .count(),
    )
    .unwrap_or(u16::MAX)
}

/// Loads the committed command behind one indexed write, once per slot.
struct Lookup<'a> {
    reader: &'a mut Reader,
    bodies: BTreeMap<u8, Intent>,
}

impl<'a> Lookup<'a> {
    fn new(reader: &'a mut Reader) -> Self {
        Self {
            reader,
            bodies: BTreeMap::new(),
        }
    }

    fn intent(&mut self, slot: u8) -> Result<&Intent> {
        if !self.bodies.contains_key(&slot) {
            let row = self.reader.row(slot)?.clone();
            let intent = self.reader.body(slot)?;
            if intent.domain != self.reader.domain
                || intent.id != row.receipt.id
                || tag(&intent)? != row.body.digest
            {
                return Err(Failure::Corrupt);
            }
            self.bodies.insert(slot, intent);
        }
        Ok(&self.bodies[&slot])
    }

    fn put(&mut self, slot: u8, ordinal: u8) -> Result<Put> {
        self.intent(slot)?
            .puts
            .get(usize::from(ordinal))
            .cloned()
            .ok_or(Failure::Corrupt)
    }

    fn document(&mut self, key: u8, version: Version) -> Result<Document> {
        let put = self.put(version.slot, version.ordinal)?;
        if put.key != key || put.time != version.time {
            return Err(Failure::Corrupt);
        }
        let text = if self.reader.erased == Some(key) {
            None
        } else {
            Some(put.value)
        };
        Ok(Document {
            slot: version.slot,
            ordinal: version.ordinal,
            key,
            time: version.time,
            text,
        })
    }
}
