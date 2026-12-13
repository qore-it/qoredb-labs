//! Exact raw-packet access frontiers for four failure domains.
use crate::{GoalError, TaskKey, canonical::sha256_hex};
use serde::{Deserialize, Serialize};

const DATA: usize = 8;
const LOCAL: usize = 4;
type Row = [u8; DATA];

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: String,
    pub task: TaskKey,
    /// Zone, packet within the zone, then coefficients over GF(256), modulus 0x11d.
    pub rows: [Vec<Vec<u8>>; 4],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transfer {
    pub counts: [u8; 4],
    pub masks: [u8; 4],
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Loss {
    pub lost: u8,
    pub subsets: u32,
    pub frontier: Vec<Transfer>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Access {
    /// Bit i means zone i is available.
    pub available: u8,
    pub rank: u8,
    pub data_reads: Vec<Option<u8>>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub schema: String,
    pub task: TaskKey,
    pub plan_sha256: String,
    pub qualification_evidence: bool,
    pub data_packets: u8,
    pub any_two: bool,
    pub access: Vec<Access>,
    pub losses: Vec<Loss>,
}

fn mul(mut x: u8, mut y: u8) -> u8 {
    let mut out = 0;
    while y != 0 {
        if y & 1 != 0 {
            out ^= x;
        }
        x = (x << 1) ^ if x >= 128 { 0x1d } else { 0 };
        y >>= 1;
    }
    out
}

fn inverse(x: u8) -> u8 {
    let mut power = x;
    let mut acc = 1;
    for _ in 1..8 {
        power = mul(power, power);
        acc = mul(acc, power);
    }
    acc
}

#[derive(Default)]
struct Basis {
    pivots: [Row; DATA],
    rank: u8,
}

impl Basis {
    fn reduce(&self, mut row: Row) -> Option<(usize, Row)> {
        for (i, pivot) in self.pivots.iter().enumerate() {
            let k = row[i];
            if k != 0 {
                if pivot[i] == 0 {
                    return Some((i, row));
                }
                for j in i..DATA {
                    row[j] ^= mul(k, pivot[j]);
                }
            }
        }
        None
    }

    fn add(&mut self, row: Row) {
        if let Some((i, r)) = self.reduce(row) {
            let k = inverse(r[i]);
            self.pivots[i] = r.map(|v| mul(k, v));
            self.rank += 1;
        }
    }
}

fn dominates(a: &[u8; 4], b: &[u8; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| x <= y)
}

fn insert(frontier: &mut Vec<Transfer>, masks: [u8; 4]) {
    let counts = masks.map(|m| m.count_ones() as u8);
    if !frontier.iter().any(|f| dominates(&f.counts, &counts)) {
        frontier.retain(|f| !dominates(&counts, &f.counts));
        frontier.push(Transfer { counts, masks });
    }
}

fn enumerate(rows: &[Vec<Row>; 4], width: usize, lost: usize, access: &mut [Access]) -> Loss {
    let mut sources = Vec::new();
    for (zone, packets) in rows.iter().enumerate() {
        if zone != lost {
            for (packet, row) in packets.iter().enumerate() {
                sources.push((zone, packet, *row));
            }
        }
    }
    let mut frontier = vec![];
    let subsets = 1u32 << sources.len();
    for selected in 0..subsets {
        let mut space = Basis::default();
        let mut masks = [0; 4];
        let mut used = 0;
        for (i, &(zone, packet, row)) in sources.iter().enumerate() {
            if selected & (1 << i) != 0 {
                masks[zone] |= 1 << packet;
                used |= 1 << zone;
                space.add(row);
            }
        }
        if rows[lost].iter().all(|&r| space.reduce(r).is_none()) {
            insert(&mut frontier, masks);
        }
        let n = selected.count_ones() as u8;
        let entry = &mut access[used];
        entry.rank = entry.rank.max(space.rank);
        for i in 0..width {
            let mut demand = [0; DATA];
            demand[i] = 1;
            if entry.data_reads[i].is_none_or(|k| n < k) && space.reduce(demand).is_none() {
                entry.data_reads[i] = Some(n);
            }
        }
    }
    frontier.sort_by_key(|f| f.counts);
    Loss {
        lost: lost as u8,
        subsets,
        frontier,
    }
}

pub fn search(bytes: &[u8]) -> Result<Report, GoalError> {
    let plan: Plan = serde_json::from_slice(bytes)?;
    plan.task.validate()?;
    let width = plan.rows[0].first().map_or(0, Vec::len);
    if plan.schema != "qoredb-goals/repair-space/v1"
        || !(1..=DATA).contains(&width)
        || plan.rows.iter().any(|packets| {
            !(1..=LOCAL).contains(&packets.len())
                || packets
                    .iter()
                    .any(|r| r.len() != width || r.iter().all(|&x| x == 0))
        })
    {
        return Err(GoalError::Invalid(
            "expected four zones of 1–4 nonzero rows of equal width 1–8".into(),
        ));
    }
    let rows = plan.rows.map(|packets| {
        packets
            .into_iter()
            .map(|packet| {
                let mut row = [0; DATA];
                row[..width].copy_from_slice(&packet);
                row
            })
            .collect()
    });
    let mut access: Vec<_> = (0..15)
        .map(|available| Access {
            available,
            rank: 0,
            data_reads: vec![None; width],
        })
        .collect();
    let losses = (0..4)
        .map(|lost| enumerate(&rows, width, lost, &mut access))
        .collect();
    // A request may ignore any available zone.
    for mask in 1..15 {
        let (prior, next) = access.split_at_mut(mask);
        for subset in prior
            .iter()
            .filter(|s| usize::from(s.available) & mask == usize::from(s.available))
        {
            for (best, k) in next[0].data_reads.iter_mut().zip(&subset.data_reads) {
                if let Some(n) = *k {
                    *best = Some(best.unwrap_or(n).min(n));
                }
            }
        }
    }
    let any_two = access
        .iter()
        .filter(|a| a.available.count_ones() == 2)
        .all(|a| usize::from(a.rank) == width);
    Ok(Report {
        schema: "qoredb-goals/repair-space-report/v1".into(),
        task: plan.task,
        plan_sha256: sha256_hex(bytes),
        qualification_evidence: false,
        data_packets: width as u8,
        any_two,
        access,
        losses,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_vectors_and_inverses() {
        assert_eq!(mul(128, 2), 0x1d);
        for i in 1..=255 {
            assert_eq!(mul(i, inverse(i)), 1);
        }
    }
}
