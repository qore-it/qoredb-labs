//! Recorded-time routing across one AB → BC placement change.
//! Zero means never. Only a separately verified installation may use a plan.
use std::collections::BTreeMap;

pub const COMMON: usize = 64;
pub const HOT: usize = 2560;
pub const OVERRIDE: usize = 3;
type Result<T> = std::result::Result<T, String>;

fn order(t: u8) -> usize {
    if t == 0 { 256 } else { usize::from(t) }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Route {
    count: usize,
    width: usize,
    tiles: Vec<u8>,
    overrides: BTreeMap<u16, u8>,
}

fn geometry(n: usize, width: usize) -> Result<usize> {
    if !(1..=65536).contains(&n) || !(1..=n).contains(&width) {
        return Err("invalid geometry".into());
    }
    Ok(n.div_ceil(width))
}

impl Route {
    /// Causal baseline: a tile switches exactly on its first update.
    pub fn earliest(first: &[u8], width: usize) -> Result<Self> {
        geometry(first.len(), width)?;
        let tiles = first
            .chunks(width)
            .map(|xs| *xs.iter().min_by_key(|&&t| order(t)).unwrap())
            .collect();
        Ok(Self {
            count: first.len(),
            width,
            tiles,
            overrides: BTreeMap::new(),
        })
    }

    pub fn switch(&self, id: u16) -> Result<u8> {
        if usize::from(id) >= self.count {
            return Err("unknown target".into());
        }
        Ok(self
            .overrides
            .get(&id)
            .copied()
            .unwrap_or(self.tiles[usize::from(id) / self.width]))
    }

    pub fn incoming(&self, id: u16, post_freeze_turn: u8) -> Result<bool> {
        let t = self.switch(id)?;
        Ok(t != 0 && post_freeze_turn >= t)
    }

    /// Minimum boundary copies for abstract nonempty, independent targets.
    /// One target may instead be a bucket requiring multiple actual values.
    pub fn seeds(&self, first: &[u8]) -> Result<Vec<u16>> {
        if self.count != first.len() {
            return Err("wrong universe".into());
        }
        let mut copy = Vec::new();
        for (i, &f) in first.iter().enumerate() {
            let target = i as u16;
            let g = self.switch(target)?;
            if order(g) > order(f) {
                return Err("switch after first change".into());
            }
            if g != f {
                copy.push(target);
            }
        }
        Ok(copy)
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut result = self.tiles.clone();
        for (id, t) in &self.overrides {
            result.extend_from_slice(&id.to_le_bytes());
            result.push(*t);
        }
        result
    }

    pub fn decode(count: usize, width: usize, bytes: &[u8]) -> Result<Self> {
        let size = geometry(count, width)?;
        let (tiles, raw) = bytes.split_at_checked(size).ok_or("truncated route")?;
        let (entries, rem) = raw.as_chunks::<OVERRIDE>();
        if !rem.is_empty() {
            return Err("partial override".into());
        }
        let mut overrides = BTreeMap::new();
        for &[a, b, t] in entries {
            let id = u16::from_le_bytes([a, b]);
            if usize::from(id) >= count
                || overrides
                    .last_key_value()
                    .is_some_and(|(&last, _)| last >= id)
                || tiles[usize::from(id) / width] == t
            {
                return Err("invalid override".into());
            }
            overrides.insert(id, t);
        }
        Ok(Self {
            count,
            width,
            tiles: tiles.to_vec(),
            overrides,
        })
    }

    pub fn exceptions(&self) -> usize {
        self.overrides.len()
    }
}

// For a tile default t all f<t need an override, f=t is free, f>t
// can use either a copy or an override. Keep only improving tie counts.
fn choices(xs: &[u8]) -> Vec<(u8, usize, usize)> {
    let mut histogram = [0; 256];
    for &f in xs {
        histogram[order(f) - 1] += 1;
    }
    let (mut earlier, mut best) = (0, 0);
    let mut options = vec![];
    for (i, equal) in histogram.into_iter().enumerate() {
        if equal > best {
            options.push(((i + 1) as u8, earlier, equal));
            best = equal;
        }
        earlier += equal;
    }
    options
}

/// Offline minimum number of copies in this specific encoding. The budget
/// counts variable grant bytes only. Not an online admission rule.
pub fn minimum(first: &[u8], width: usize, budget: usize) -> Result<Route> {
    let n = first.len();
    let tiles = geometry(n, width)?;
    if budget < tiles || budget > HOT {
        return Err("outside staging allowance".into());
    }
    let room = ((budget - tiles) / OVERRIDE).min(n);
    let mut scores = vec![0; room + 1];
    let mut trace = Vec::with_capacity(tiles);
    for xs in first.chunks(width) {
        let options = choices(xs);
        let mut row = vec![(0u8, 0u16); room + 1];
        // Reverse traversal leaves earlier scores untouched. At cost
        // zero read the previous score before assigning the new one.
        for left in (0..=room).rev() {
            let mut best = 0;
            for &(t, cost, gain) in &options {
                if cost > left {
                    break;
                }
                let value = scores[left - cost] + gain;
                if value > best {
                    best = value;
                    row[left] = (t, cost as u16);
                }
            }
            scores[left] = best;
        }
        trace.push(row);
    }
    let mut plan = Route {
        count: n,
        width,
        tiles: vec![0; tiles],
        overrides: BTreeMap::new(),
    };
    let mut remaining = room;
    for (i, row) in trace.iter().enumerate().rev() {
        let (t, cost) = row[remaining];
        plan.tiles[i] = t;
        remaining -= usize::from(cost);
    }
    for (i, &f) in first.iter().enumerate() {
        if order(f) < order(plan.tiles[i / width]) {
            plan.overrides.insert(i as u16, f);
        }
    }
    // Each spare exception can eliminate one more boundary copy.
    for (i, &f) in first.iter().enumerate() {
        if plan.exceptions() == room {
            break;
        }
        if order(f) > order(plan.tiles[i / width]) {
            plan.overrides.insert(i as u16, f);
        }
    }
    if plan.seeds(first)?.len() != n.saturating_sub(scores[room] + room) {
        return Err("invalid optimization witness".into());
    }
    Ok(plan)
}
