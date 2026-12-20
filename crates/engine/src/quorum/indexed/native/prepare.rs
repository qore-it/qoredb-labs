//! Private per-input work. Nothing knows which inputs commit until binding.
use super::*;
use std::time::Instant;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug)]
pub struct Construction {
    pub member: u8,
    pub through: u64,
    pub policy: u8,
    pub early: bool,
    pub transcript_bytes: u64,
    pub reparsed_bytes: u64,
    pub feature_bytes: u64,
    pub feature_tokens: u64,
    pub discarded_bytes: u64,
    pub discarded_tokens: u64,
    pub packed_bytes: u64,
    pub frame: Vec<u8>,
    pub feature_ns: u64,
    pub encode_ns: u64,
}

#[derive(Default)]
struct Part {
    id: u64,
    stamp: String,
    lengths: Vec<(u8, i64, u16)>,
    terms: Vec<u16>,
    bytes: u64,
    tokens: u64,
}

pub(in crate::quorum::indexed) struct Prepared {
    policy: Policy,
    parts: Vec<Part>,
    work_ns: u64,
}

fn ns(t: Instant) -> Result<u64> {
    t.elapsed()
        .as_nanos()
        .try_into()
        .map_err(|_| Failure::Limit)
}

impl Prepared {
    pub(in crate::quorum::indexed) fn new(policy: Policy) -> Self {
        Self {
            policy,
            parts: Vec::with_capacity(WIDTH),
            work_ns: 0,
        }
    }

    pub(in crate::quorum::indexed) fn add(&mut self, input: &tx::Input, stamp: &str) -> Result<()> {
        let start = Instant::now();
        if self.parts.len() >= WIDTH {
            return Err(Failure::Limit);
        }
        let mut part = Part {
            id: input.id,
            stamp: stamp.to_owned(),
            ..Part::default()
        };
        for write in &input.writes {
            let text = write.edit.text().ok_or(Failure::Invalid)?;
            part.bytes += text.len() as u64;
            let mut count = 0u16;
            for word in text.split_ascii_whitespace() {
                count = count.checked_add(1).ok_or(Failure::Limit)?;
                if self.policy != Policy::Scan {
                    part.terms.push(filter::fingerprint(word));
                }
            }
            part.tokens += u64::from(count);
            part.lengths.push((write.key, write.time, count));
        }
        part.terms.sort_unstable();
        part.terms.dedup();
        self.parts.push(part);
        self.work_ns += ns(start)?;
        Ok(())
    }

    fn select(self, r: &Bound, work: &mut Construction) -> Result<Metadata> {
        require(self.parts.len() == WIDTH && self.policy.code() == work.policy)?;
        let mut groups = std::array::from_fn(|_| Vec::new());
        let mut lengths = vec![];
        let mut costs = [0; WIDTH];
        for (i, (part, request)) in self.parts.into_iter().zip(&r.index.requests).enumerate() {
            require(part.id == request.0 && part.stamp == request.3)?;
            work.feature_bytes += part.bytes;
            work.feature_tokens += part.tokens;
            if request.4 != Verdict::Committed {
                work.discarded_bytes += part.bytes;
                work.discarded_tokens += part.tokens;
                continue;
            }
            costs[i] = request.2;
            for (ord, (key, time, n)) in part.lengths.into_iter().enumerate() {
                require(r.index.keys.contains(&Key(key, time, i, ord as u16)))?;
                lengths.push((key, n));
            }
            groups[i] = part.terms;
        }
        lengths.sort_unstable();
        require(lengths.len() == r.index.keys.len())?;
        let filter = filter::Filter::from_sorted(self.policy, &groups, costs)?;
        work.feature_ns = self.work_ns;
        Ok(Metadata { lengths, filter })
    }
}

pub(in crate::quorum::indexed) fn construct(
    r: &Bound,
    member: u8,
    policy: Policy,
    prepared: Option<Prepared>,
    previous: Option<&[u8]>,
) -> Result<(Metadata, Construction)> {
    if r.bytes.len() > 6 * PAGE {
        return Err(Failure::Limit);
    }
    require(previous.is_some() == r.index.previous.is_some())?;
    let total = r.index.requests.iter().map(|e| e.2 as u64).sum();
    let mut work = Construction {
        member,
        through: r.index.tip.slot,
        policy: policy.code(),
        early: prepared.is_some(),
        transcript_bytes: total,
        reparsed_bytes: 0,
        feature_bytes: 0,
        feature_tokens: 0,
        discarded_bytes: 0,
        discarded_tokens: 0,
        packed_bytes: 0,
        frame: vec![],
        feature_ns: 0,
        encode_ns: 0,
    };
    let metadata = if let Some(p) = prepared {
        p.select(r, &mut work)?
    } else {
        let start = Instant::now();
        let (metadata, bytes, tokens) = Metadata::late(r, policy)?;
        work.reparsed_bytes = total;
        work.feature_bytes = bytes;
        work.feature_tokens = tokens;
        work.feature_ns = ns(start)?;
        metadata
    };
    let start = Instant::now();
    let stamp = previous.map_or_else(|| "0".repeat(64), hash);
    work.frame = tape::envelope(r, &metadata, member, policy, &stamp)?;
    let overhead = 74 + 64 + 1 + metadata.lengths.len() * 3 + WIDTH * 3;
    work.packed_bytes = (work.frame.len() - r.bytes.len() - overhead) as u64;
    work.encode_ns = ns(start)?;
    Ok((metadata, work))
}
