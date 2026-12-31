//! Pinned reads follow branch ancestry only as far as the fork, even
//! after the parent changes. Positions are resolved at the current root.
use super::{
    Decision, Engine, Error, MAX_DEPTH, MAX_PAGE, MAX_REPLY, Pin, Result,
    catalog::{self, EventRef, Index, Session},
    id, tree,
};
use qoredb::Version;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangePage {
    pub pin: Pin,
    pub items: Vec<Version>,
    /// Resume strictly after this examined entity on the same pin and bounds.
    pub next: Option<String>,
    pub examined: usize,
}

pub(super) struct Located<'a> {
    pub branch: &'a str,
    pub sequence: u64,
    pub at: EventRef,
    #[cfg(test)]
    pub origin: Option<super::packs::Address>,
}

impl Session<'_> {
    pub fn lineage(&mut self, pin: &Pin) -> Result<Vec<Pin>> {
        let mut chain = vec![];
        let mut current = pin.clone();
        for _ in 0..=MAX_DEPTH {
            let branch = self.validate_pin(&current)?;
            chain.push(current.clone());
            let Some(mut parent) = branch.parent else {
                return Ok(chain);
            };
            parent.sequence = parent.sequence.min(current.sequence);
            current = parent;
        }
        Err(Error::Corrupt("cyclic ancestry"))
    }

    pub fn at(&mut self, chain: &[Pin], name: &str) -> Result<Option<Version>> {
        self.locate(chain, name)?
            .map(|found| self.materialize(found, name))
            .transpose()
    }

    pub fn locate<'a>(&mut self, chain: &'a [Pin], name: &str) -> Result<Option<Located<'a>>> {
        let root = self.head.state.clone();
        for (i, pin) in chain.iter().enumerate() {
            let prefix = catalog::entity(&pin.branch, name);
            let upper = catalog::event(&pin.branch, name, pin.sequence);
            let Some((key, raw)) = tree::floor(self, &root, &upper)? else {
                continue;
            };
            if !key.starts_with(&prefix) {
                continue;
            }
            let seq = u64::from_be_bytes(
                key[prefix.len()..]
                    .try_into()
                    .map_err(|_| Error::Corrupt("bad version key"))?,
            );
            if seq == 0 || seq > pin.sequence || chain.get(i + 1).is_some_and(|p| p.sequence >= seq)
            {
                return Err(Error::Corrupt("version outside branch"));
            }
            #[cfg(test)]
            let (at, origin) = match &self.head.eyelet {
                Some(route) => route.decode_event(&raw)?,
                None => (serde_json::from_slice(&raw)?, None),
            };
            return Ok(Some(Located {
                branch: &pin.branch,
                sequence: seq,
                #[cfg(not(test))]
                at: serde_json::from_slice(&raw)?,
                #[cfg(test)]
                at,
                #[cfg(test)]
                origin,
            }));
        }
        Ok(None)
    }

    pub fn materialize(&mut self, found: Located<'_>, name: &str) -> Result<Version> {
        let at = found.at;
        #[cfg(test)]
        let mut record = match found.origin {
            Some(origin) => self.routed_decision(at.position, origin)?,
            None => self.decision(at.position)?,
        };
        #[cfg(not(test))]
        let mut record = self.decision(at.position)?;
        let idx = usize::from(at.ordinal);
        if record.branch != found.branch
            || record.outcome.sequence != Some(found.sequence)
            || !record
                .events
                .get(idx)
                .is_some_and(|e| e.entity == name && e.id.ordinal == at.ordinal)
        {
            return Err(Error::Corrupt("entity address mismatch"));
        }
        let event = record.events.swap_remove(idx);
        #[cfg(test)]
        super::clasp::check(at, &event)?;
        Ok(event)
    }

    // Seek past the entire run of versions for each key. A key created
    // after the pin is still examined, but its content cannot escape.
    pub fn candidates(
        &mut self,
        chain: &[Pin],
        start: &str,
        end: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<BTreeSet<String>> {
        let root = self.head.state.clone();
        let mut names = BTreeSet::new();
        for p in chain {
            let prefix = catalog::named(b'V', &p.branch);
            let mut lower = catalog::entity(&p.branch, start);
            if let Some(last) = after {
                lower = catalog::event(&p.branch, last, u64::MAX);
                lower.push(0);
            }
            let upper = catalog::entity(&p.branch, end);
            for _ in 0..limit {
                let Some((key, _)) = tree::ceiling(self, &root, &lower)? else {
                    break;
                };
                if key >= upper {
                    break;
                }
                let name = catalog::decode_name(&key, &prefix)?;
                if name.as_str() < start
                    || name.as_str() >= end
                    || after.is_some_and(|v| name.as_str() <= v)
                {
                    return Err(Error::Corrupt("range outside bounds"));
                }
                lower = catalog::event(&p.branch, &name, u64::MAX);
                lower.push(0);
                if key >= lower {
                    return Err(Error::Corrupt("range made no progress"));
                }
                names.insert(name);
            }
        }
        Ok(names)
    }

    pub fn by_name(&mut self, branch: &str, request: &str) -> Result<Option<Decision>> {
        let Some(position) = self.position(branch, request)? else {
            return Ok(None);
        };
        let d = self.decision(position)?;
        if d.branch != branch || d.outcome.request_id != request {
            return Err(Error::Corrupt("wrong retry address"));
        }
        Ok(Some(d))
    }
}

pub(super) fn bounds(start: &str, end: &str) -> Result<()> {
    id(start)?;
    id(end)?;
    if start >= end {
        return Err(Error::Invalid("invalid half-open range"));
    }
    Ok(())
}

pub(super) fn page_size(limit: usize) -> Result<()> {
    if !(1..=MAX_PAGE).contains(&limit) {
        return Err(Error::Limit("page size must be 1..=256"));
    }
    Ok(())
}

impl Engine {
    pub fn pin(&mut self, branch: &str, sequence: Option<u64>) -> Result<Pin> {
        self.run(|s| {
            let latest = s.branch(branch)?.through;
            let sequence = sequence.unwrap_or(latest);
            if sequence > latest {
                return Err(Error::Invalid("future pin"));
            }
            Ok(Pin {
                store_id: s.head.domain,
                branch: branch.to_owned(),
                sequence,
            })
        })
    }

    /// Includes tombstones; `None` is not a deleted or unavailable record.
    pub fn get(&mut self, pin: &Pin, entity: &str) -> Result<Option<Version>> {
        id(entity)?;
        self.run(|s| {
            let chain = s.lineage(pin)?;
            s.at(&chain, entity)
        })
    }

    /// Current live versions at a recorded cut, ordered by UTF-8 key.
    /// Limits examined keys as well as results. A page may be empty with a continuation.
    pub fn range(
        &mut self,
        pin: &Pin,
        start: &str,
        end: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<RangePage> {
        bounds(start, end)?;
        page_size(limit)?;
        if let Some(k) = after {
            id(k)?;
            if k < start || k >= end {
                return Err(Error::Invalid("continuation outside range"));
            }
        }
        self.run(|s| {
            let chain = s.lineage(pin)?;
            let keys = s.candidates(&chain, start, end, after, limit + 1)?;
            let mut items = vec![];
            let mut bytes = 0;
            let mut examined = 0;
            let mut last = None;
            let mut complete = true;
            for key in keys {
                if examined == limit {
                    complete = false;
                    break;
                }
                if let Some(v) = s.at(&chain, &key)?
                    && !v.operation.is_deleted()
                {
                    bytes += serde_json::to_vec(&v)?.len();
                    if bytes > MAX_REPLY {
                        complete = false;
                        break;
                    }
                    items.push(v);
                }
                examined += 1;
                last = Some(key);
            }
            Ok(RangePage {
                pin: pin.clone(),
                items,
                next: if complete { None } else { last },
                examined,
            })
        })
    }

    pub fn outcome(&mut self, branch: &str, request_id: &str) -> Result<Option<Decision>> {
        self.run(|s| {
            s.branch(branch)?;
            s.by_name(branch, request_id)
        })
    }
    pub fn decision(&mut self, position: u64) -> Result<Decision> {
        self.run(|s| s.decision(position))
    }

    /// Successful transactions only, including inherited ones.
    pub fn feed(&mut self, pin: &Pin, after: u64, limit: usize) -> Result<Vec<Decision>> {
        page_size(limit)?;
        if after > pin.sequence {
            return Err(Error::Invalid("feed offset beyond pin"));
        }
        self.run(|s| {
            let chain = s.lineage(pin)?;
            let mut rows = vec![];
            let mut bytes = 0;
            for i in 1..=(pin.sequence - after).min(limit as u64) {
                let seq = after + i;
                let origin = chain
                    .iter()
                    .rev()
                    .find(|p| p.sequence >= seq)
                    .ok_or(Error::Corrupt("feed ancestry"))?;
                let key = catalog::feed(&origin.branch, seq);
                let pos = s
                    .fetch::<u64>(Index::State, &key)?
                    .ok_or(Error::Corrupt("missing transaction"))?;
                let d = s.decision(pos)?;
                if d.branch != origin.branch || d.outcome.sequence != Some(seq) {
                    return Err(Error::Corrupt("feed address mismatch"));
                }
                bytes += serde_json::to_vec(&d)?.len();
                if bytes > MAX_REPLY {
                    break;
                }
                rows.push(d);
            }
            Ok(rows)
        })
    }
}
