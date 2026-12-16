//! Maximum-weight matching on same-key predecessor paths within one sealed range.
use super::*;

#[derive(Default, Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) struct PlanWork {
    pub candidates: u64,
    pub candidate_reads: u64,
    pub selected_reads: u64,
    pub independent_bytes: u64,
    pub greedy_saved_bytes: u64,
    pub optimal_saved_bytes: u64,
    pub read_cost_bytes: u64,
    pub penalty_units: u64,
}

impl PlanWork {
    pub(crate) fn add(&mut self, b: Self) {
        self.candidates = self.candidates.saturating_add(b.candidates);
        self.candidate_reads = self.candidate_reads.saturating_add(b.candidate_reads);
        self.selected_reads = self.selected_reads.saturating_add(b.selected_reads);
        self.independent_bytes = self.independent_bytes.saturating_add(b.independent_bytes);
        self.greedy_saved_bytes = self.greedy_saved_bytes.saturating_add(b.greedy_saved_bytes);
        self.optimal_saved_bytes = self
            .optimal_saved_bytes
            .saturating_add(b.optimal_saved_bytes);
        self.read_cost_bytes = self.read_cost_bytes.saturating_add(b.read_cost_bytes);
        self.penalty_units = self.penalty_units.saturating_add(b.penalty_units);
    }
}

struct Link {
    parent: usize,
    delta: Vec<u8>,
    gain: u64,
    hits: u64,
    cost: u64,
}

impl Link {
    fn penalty(&self) -> u64 {
        self.cost.min(self.gain)
    }
}

#[derive(Default, Clone, Copy)]
struct State {
    best: (u64, u64),
    skip: (u64, u64),
    take: bool,
}

fn matching(edges: &[Option<Link>], weighted: bool) -> Result<Vec<bool>> {
    let mut choices = vec![State::default(); edges.len()];
    let mut used = vec![false; edges.len()];
    for (i, edge) in edges.iter().enumerate() {
        let Some(edge) = edge else {
            continue;
        };
        let p = edge.parent;
        if p >= i || used[p] {
            return Err(Error::Corrupt("branched or cyclic packing path"));
        }
        used[p] = true;
        let skip = choices[p].best;
        let weight = 8 * edge.gain - if weighted { edge.penalty() } else { 0 };
        let take = (choices[p].skip.0 + weight, choices[p].skip.1 + edge.gain);
        choices[i] = State {
            best: take.max(skip),
            skip,
            take: take > skip,
        };
    }
    let mut result = vec![false; edges.len()];
    used.fill(false);
    for (i, edge) in edges.iter().enumerate().rev() {
        if let Some(edge) = edge
            && choices[i].take
            && !used[i]
        {
            result[i] = true;
            used[edge.parent] = true;
        }
    }
    Ok(result)
}

fn links(
    groups: &[Transaction],
    frames: &[&[u8]],
    hits: &[u64],
    proof: usize,
) -> Result<Vec<Option<Link>>> {
    let first = groups[0].sequence;
    let mut counts = vec![0u64; groups.len()];
    for &position in hits {
        if let Some(offset) = position.checked_sub(first)
            && let Ok(index) = usize::try_from(offset)
            && let Some(value) = counts.get_mut(index)
        {
            *value += 1;
        }
    }
    let mut links: Vec<_> = (0..groups.len()).map(|_| None).collect();
    for (i, tx) in groups.iter().enumerate() {
        if !single_put(tx) {
            continue;
        }
        let Some(parent) = tx.events[0]
            .predecessor
            .and_then(|id| id.transaction.checked_sub(first))
            .and_then(|index| usize::try_from(index).ok())
            .filter(|&p| p < i)
        else {
            continue;
        };
        let raw = frames[i];
        let logical = declared_size(raw)?;
        if logical > LIMIT || !related(tx, &groups[parent]) {
            continue;
        }
        let base = frames[parent];
        let Some(delta) = reference(tx, &compact::encode(tx), logical, base, raw.len())? else {
            continue;
        };
        let gain = (raw.len() - delta.len()) as u64;
        let extra = ((base.len() + proof) as u64).saturating_sub(gain);
        links[i] = Some(Link {
            parent,
            delta,
            gain,
            hits: counts[i],
            cost: counts[i] * extra,
        });
    }
    Ok(links)
}

impl PackWork {
    pub(crate) fn plan(
        &mut self,
        groups: &[Transaction],
        originals: &[Vec<u8>],
        bytes: &mut Vec<u8>,
        offsets: &mut [u32],
        hits: &[u64],
        proof: usize,
    ) -> Result<PlanWork> {
        let mut start = 0;
        let frames: Vec<_> = offsets
            .iter()
            .map(|&end| {
                let frame = &bytes[start..end as usize];
                start = end as usize;
                frame
            })
            .collect();
        let edges = links(groups, &frames, hits, proof)?;
        let best = matching(&edges, false)?;
        let chosen = if hits.is_empty() {
            best.clone()
        } else {
            matching(&edges, true)?
        };
        let mut report = PlanWork {
            independent_bytes: bytes.len() as u64,
            ..Default::default()
        };
        let mut greedy = vec![false; edges.len()];
        let mut out = Vec::with_capacity(bytes.len());
        for (i, link) in edges.iter().enumerate() {
            let mut stored = frames[i];
            if let Some(link) = link {
                report.candidates += 1;
                report.candidate_reads += link.hits;
                if !greedy[link.parent] {
                    greedy[i] = true;
                    report.greedy_saved_bytes += link.gain;
                }
                if best[i] {
                    report.optimal_saved_bytes += link.gain;
                }
                if chosen[i] {
                    if chosen[link.parent]
                        || canonical(&groups[i])?.as_slice() != unpack(&originals[i])?.as_ref()
                    {
                        return Err(Error::Corrupt("invalid planned reference source"));
                    }
                    report.selected_reads += link.hits;
                    report.read_cost_bytes += link.cost;
                    report.penalty_units += link.penalty();
                    self.independent -= u64::from(stored[4] == DENSE);
                    self.temporal += 1;
                    self.anchor_bytes += frames[link.parent].len() as u64;
                    stored = &link.delta;
                }
            }
            out.extend_from_slice(stored);
            offsets[i] = out.len() as u32;
        }
        let saved = report
            .independent_bytes
            .checked_sub(out.len() as u64)
            .ok_or(Error::Corrupt("packing plan expanded"))?;
        if saved > report.optimal_saved_bytes
            || report.penalty_units > saved
            || 8 * saved < 7 * report.optimal_saved_bytes + report.penalty_units
            || report.optimal_saved_bytes < report.greedy_saved_bytes
        {
            return Err(Error::Corrupt("packing plan violated its saving bound"));
        }
        *bytes = out;
        Ok(report)
    }
}

#[cfg(test)]
mod tests;
