//! Search over a checked, append-only inline history. Never selects a quorum.
use super::*;
use crate::handoff::branches::Document;
use record::Bound;

mod filter;
mod prepare;
mod tape;
#[cfg(test)]
mod tests;
pub use filter::Policy;
pub use prepare::Construction;
pub(super) use prepare::{Prepared, construct};
pub use tape::{Archive, Recovery};

fn tokens(s: &str) -> Vec<String> {
    s.split_ascii_whitespace()
        .map(str::to_ascii_lowercase)
        .collect()
}

pub(super) struct Metadata {
    lengths: Vec<(u8, u16)>,
    filter: filter::Filter,
}

impl Metadata {
    pub(super) fn build(record: &Bound, mode: Policy) -> Result<Self> {
        Ok(Self::late(record, mode)?.0)
    }

    fn late(record: &Bound, mode: Policy) -> Result<(Self, u64, u64)> {
        if record.bytes.len() > 6 * PAGE {
            return Err(Failure::Limit);
        }
        let mut groups = std::array::from_fn(|_| Vec::new());
        let mut costs = [0; WIDTH];
        let mut lengths = vec![];
        let mut bytes = 0;
        let mut tokens_read = 0;
        for (i, entry) in record.index.requests.iter().enumerate() {
            let (input, n) = record.input(i)?;
            costs[i] = n as usize;
            if entry.4 != Verdict::Committed {
                continue;
            }
            for (ord, write) in input.writes.iter().enumerate() {
                let key = Key(write.key, write.time, i, ord as u16);
                require(record.index.keys.contains(&key))?;
                let text = write.edit.text().ok_or(Failure::Invalid)?;
                let words = tokens(text);
                bytes += text.len() as u64;
                tokens_read += words.len() as u64;
                lengths.push((
                    write.key,
                    u16::try_from(words.len()).map_err(|_| Failure::Limit)?,
                ));
                groups[i].extend(words);
            }
        }
        lengths.sort_unstable();
        require(lengths.len() == record.index.keys.len())?;
        let filter = filter::Filter::build(mode, &groups, costs)?;
        Ok((Self { lengths, filter }, bytes, tokens_read))
    }

    fn bytes(&self) -> Vec<u8> {
        let mut out = vec![self.lengths.len() as u8];
        for (key, n) in &self.lengths {
            out.push(*key);
            out.extend(n.to_be_bytes());
        }
        out.extend(self.filter.bytes());
        out
    }
}

pub struct Ranked {
    pub items: Vec<Hit>,
    pub total: usize,
    pub positions: Vec<u64>,
    pub input_bytes: u64,
}

fn docs(record: &Bound, i: usize) -> Result<(Vec<Document>, u64)> {
    let (t, n) = record.input(i)?;
    let slot = record.index.parent.slot + i as u64 + 1;
    let list = (0..t.writes.len())
        .map(|j| Reader::document(&t, slot, j as u16))
        .collect::<Result<_>>()?;
    Ok((list, n))
}

pub(super) fn search(parts: &[(&Bound, &Metadata)], through: u64, q: &Query) -> Result<Ranked> {
    if q.start >= q.end
        || q.select != Select::Latest
        || q.text.as_ref().is_none_or(|s| s.len() > 4096)
    {
        return Err(branches::Error::Invalid.into());
    }
    let terms = tokens(q.text.as_deref().ok_or(Failure::Invalid)?);
    if terms.is_empty() {
        return Err(branches::Error::Invalid.into());
    }
    let mut candidates = vec![];
    let mut positions = vec![];
    let (mut input_bytes, mut n, mut length) = (0, 0, 0);
    for &(record, metadata) in parts {
        let page = &record.index;
        for (key, (_, len)) in page.keys.iter().zip(&metadata.lengths) {
            if page.parent.slot + (key.2 as u64) < through {
                n += 1;
                length += u64::from(*len);
            }
        }
        for (i, request) in page.requests.iter().enumerate() {
            let slot = page.parent.slot + i as u64 + 1;
            if slot > through
                || request.4 != Verdict::Committed
                || !metadata.filter.may_match(i, &terms)?
            {
                continue;
            }
            let (docs, bytes) = docs(record, i)?;
            positions.push(slot);
            input_bytes += bytes;
            candidates.extend(docs);
        }
    }
    let mut items = branches::rank_candidates(q, &terms, candidates, n, length)?;
    let total = items.len();
    items.truncate(64);
    Ok(Ranked {
        items,
        total,
        positions,
        input_bytes,
    })
}

struct Segment {
    record: Bound,
    metadata: Metadata,
}

impl Archive {
    fn at(&self, through: u64) -> Result<()> {
        if through > self.tip.slot {
            return Err(Failure::Stale);
        }
        Ok(())
    }

    pub fn rank(&self, through: u64, query: &Query) -> Result<Ranked> {
        self.at(through)?;
        let parts = self
            .segments
            .iter()
            .map(|s| (&s.record, &s.metadata))
            .collect::<Vec<_>>();
        search(&parts, through, query)
    }

    pub fn terms(&self) -> Result<BTreeSet<String>> {
        let mut all = BTreeSet::new();
        for row in self.feed(self.tip.slot)? {
            for doc in row.changes {
                all.extend(tokens(doc.edit.text().ok_or(Failure::Corrupt)?));
            }
        }
        Ok(all)
    }

    pub fn point(&self, through: u64, key: u8, select: Select) -> Result<Option<Document>> {
        self.at(through)?;
        let until = match select {
            Select::Latest => i64::MAX,
            Select::Effective(at) => at,
            _ => return Err(Failure::Invalid),
        };
        if key == 255 {
            return Err(Failure::Invalid);
        }
        for s in &self.segments {
            let p = &s.record.index;
            if let Ok(index) = p.keys.binary_search_by_key(&key, |k| k.0) {
                let Key(_, time, i, ord) = p.keys[index];
                let slot = p.parent.slot + i as u64 + 1;
                if slot > through || time > until {
                    return Ok(None);
                }
                let (input, _) = s.record.input(i)?;
                return Reader::document(&input, slot, ord).map(Some);
            }
        }
        Ok(None)
    }

    pub fn feed(&self, through: u64) -> Result<Vec<Delivery>> {
        self.at(through)?;
        let mut out = vec![];
        for slot in 0..through as usize {
            let r = &self.segments[slot / WIDTH].record;
            let i = slot % WIDTH;
            let request = &r.index.requests[i];
            if request.4 == Verdict::Committed {
                out.push(Delivery {
                    position: slot as u64 + 1,
                    branch: 0,
                    request: request.0,
                    changes: docs(r, i)?.0,
                });
            }
        }
        Ok(out)
    }

    pub fn retry(&self, through: u64, id: u64, raw: &[u8]) -> Result<Option<Decision>> {
        self.at(through)?;
        for s in &self.segments {
            let page = &s.record.index;
            for (i, e) in page.requests.iter().enumerate() {
                if e.0 != id {
                    continue;
                }
                let sequence = page.parent.slot + i as u64 + 1;
                if sequence > through {
                    return Ok(None);
                }
                let (t, _) = s.record.input(i)?;
                if canonical(&t)? != raw {
                    return Err(Failure::Invalid);
                }
                let events = page.keys.iter().filter(|k| k.2 == i).count() as u16;
                return Ok(Some(Decision {
                    verdict: e.4,
                    receipt: Receipt {
                        store_id: page.config.domain,
                        sequence,
                        events,
                    },
                }));
            }
        }
        Ok(None)
    }

    pub fn widths(&self) -> Vec<[u8; 8]> {
        self.segments
            .iter()
            .map(|s| s.metadata.filter.widths())
            .collect()
    }
}
