//! A partial order of durable events in two active failure zones.

use super::{GoalError, invalid};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    A,
    B,
}

/// Online two-zone bound, not a serving or durability certificate.
#[derive(Default, Debug)]
pub struct Depth {
    events: Vec<(Zone, usize)>,
    maxima: [usize; 2],
}

impl Depth {
    /// Only list durable predecessors without which this event cannot persist.
    pub fn push(&mut self, zone: Zone, parents: &[usize]) -> Result<usize, GoalError> {
        let mut height = 1;
        for &p in parents {
            let &(other, depth) = self
                .events
                .get(p)
                .ok_or_else(|| invalid("unknown durable predecessor"))?;
            height = height.max(depth + usize::from(zone != other));
        }
        self.events.push((zone, height));
        let slot = usize::from(zone == Zone::B);
        self.maxima[slot] = self.maxima[slot].max(height);
        Ok(self.maxima[0].min(self.maxima[1]))
    }
}

#[derive(Debug)]
pub struct Bound {
    pub ideals: usize,
    pub depth: u32,
    /// Maximum release in multiples of the allowed recovery interval.
    pub steps: u32,
    /// Adjacent masks leave one survivor's observations identical.
    pub path: Vec<usize>,
}

/// Event i may require any subset of events 0..i. A bit in `a` selects
/// the first zone; remaining events belong to the second.
pub fn bound(parents: &[usize], a: usize) -> Result<Bound, GoalError> {
    if !(2..=16).contains(&parents.len()) {
        return Err(invalid("expected 2 to 16 events"));
    }
    let full = (1usize << parents.len()) - 1;
    if a == 0 || a >= full {
        return Err(invalid("expected both zones"));
    }
    let zones = [a, full ^ a];
    let mut depths = [0u32; 16];
    let mut past = [0usize; 16];
    for (i, &required) in parents.iter().enumerate() {
        let bit = 1 << i;
        if required >= bit {
            return Err(invalid("expected topological event order"));
        }
        let mut depth = 1;
        past[i] = bit;
        for j in 0..i {
            if required & (1 << j) != 0 {
                let different = ((a >> i) ^ (a >> j)) & 1;
                depth = depth.max(depths[j] + different as u32);
                past[i] |= past[j];
            }
        }
        depths[i] = depth;
    }

    let none = usize::MAX;
    let mut heads = vec![[none; 2]; full + 1];
    let mut next = vec![[none; 2]; full + 1];
    let mut distance = vec![u32::MAX; full + 1];
    let mut previous = vec![none; full + 1];
    let mut queue = Vec::new();
    let mut ideals = 0;
    for cut in 0..=full {
        if parents
            .iter()
            .enumerate()
            .any(|(i, &requires)| cut & (1 << i) != 0 && requires & !cut != 0)
        {
            continue;
        }
        ideals += 1;
        for (i, zone) in zones.iter().enumerate() {
            let view = cut & zone;
            next[cut][i] = heads[view][i];
            heads[view][i] = cut;
        }
        if zones.iter().any(|z| cut & z == 0) {
            distance[cut] = 0;
            queue.push(cut);
        }
    }

    // Multi-source shortest paths; visit each survivor equivalence class once.
    let mut index = 0;
    while index < queue.len() {
        let cut = queue[index];
        index += 1;
        for (i, zone) in zones.iter().enumerate() {
            let view = cut & zone;
            let mut other = heads[view][i];
            heads[view][i] = none;
            while other != none {
                if distance[other] == u32::MAX {
                    distance[other] = distance[cut] + 1;
                    previous[other] = cut;
                    queue.push(other);
                }
                other = next[other][i];
            }
        }
    }
    if ideals != queue.len() {
        return Err(invalid("unbounded component"));
    }
    let mut seen = vec![[None; 2]; full + 1];
    for &cut in &queue {
        let d = distance[cut];
        let mut ending = [0, 0];
        for (i, &value) in depths[..parents.len()].iter().enumerate() {
            let bit = 1 << i;
            if cut & bit == 0 {
                continue;
            }
            let side = usize::from(a & bit == 0);
            ending[side] = ending[side].max(value);
            let smaller = distance[cut ^ bit];
            if smaller != u32::MAX && smaller > d {
                return Err(invalid("nonmonotone solution"));
            }
        }
        for (i, z) in zones.iter().enumerate() {
            let min = seen[cut & z][i].get_or_insert(d);
            if d > *min + 1 {
                return Err(invalid("ambiguous release"));
            }
        }
        if d != ending[0].min(ending[1]) {
            return Err(invalid("zone minimum disagrees with cut graph"));
        }
    }
    // Separately construct the alternating survivor closures, without BFS.
    let mut remaining = full;
    let depth = *depths.iter().max().unwrap();
    for step in 0..depth {
        let visible = remaining & zones[(step % 2) as usize];
        remaining = past
            .iter()
            .enumerate()
            .filter(|(i, _)| visible & (1 << i) != 0)
            .fold(0, |bits, (_, p)| bits | p);
    }
    if zones.iter().all(|z| remaining & z != 0) {
        return Err(invalid("alternating deletion failed"));
    }
    let mut path = vec![full];
    let mut cursor = full;
    while previous[cursor] != none {
        cursor = previous[cursor];
        path.push(cursor);
    }
    Ok(Bound {
        ideals,
        depth,
        steps: distance[full],
        path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_cross_zone_dependencies_can_raise_the_limit() {
        let local = bound(&[0, 1, 2, 0, 8, 16], 7).unwrap();
        assert_eq!((local.steps, local.depth, local.ideals), (1, 1, 16));
        let wave = bound(&[0, 0, 3, 3, 15, 15], 21).unwrap();
        assert_eq!((wave.steps, wave.depth, wave.ideals), (3, 3, 10));
        let serial = bound(&[0, 1, 2, 4, 8, 16], 21).unwrap();
        assert_eq!((serial.steps, serial.depth, serial.ideals), (5, 6, 7));
        assert_eq!(serial.path, [63, 31, 15, 7, 3, 1]);
    }

    #[test]
    fn rejects_cyclic_or_mislabelled_events() {
        for (input, a) in [(&[0, 2], 1), (&[2, 0], 1), (&[0, 1], 3), (&[0, 0], 4)] {
            assert!(bound(input, a).is_err());
        }
        assert!(bound(&[0; 17], 1).is_err());
    }

    #[test]
    fn no_credit_for_repeated_local_work_or_forward_references() {
        let mut tracker = Depth::default();
        assert!(tracker.push(Zone::A, &[0]).is_err());
        assert_eq!(tracker.push(Zone::A, &[]).unwrap(), 0);
        assert_eq!(tracker.push(Zone::B, &[]).unwrap(), 1);
        assert_eq!(tracker.push(Zone::B, &[1]).unwrap(), 1);
        assert_eq!(tracker.push(Zone::B, &[0, 2]).unwrap(), 1);
        assert_eq!(tracker.push(Zone::A, &[1]).unwrap(), 2);
        for i in 5..10000 {
            assert_eq!(tracker.push(Zone::A, &[i - 1]).unwrap(), 2);
        }
        assert_eq!(tracker.push(Zone::B, &[9999]).unwrap(), 2);
        assert_eq!(tracker.push(Zone::A, &[3]).unwrap(), 3);
    }
}
