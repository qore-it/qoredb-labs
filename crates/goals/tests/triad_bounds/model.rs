//! Finite raw-packet layouts and exact subset/load enumeration.
use std::collections::BTreeSet;

pub type ZonePackets = [Vec<u8>; 4];

pub fn triad_groups() -> Vec<ZonePackets> {
    let mut groups = Vec::with_capacity(4);
    for parity in 0..4 {
        let mut zones: ZonePackets = std::array::from_fn(|_| Vec::new());
        zones[parity].push(7);
        zones[(parity + 1) % 4] = vec![2, 4];
        zones[(parity + 2) % 4] = vec![1, 4];
        zones[(parity + 3) % 4] = vec![1, 2];
        groups.push(zones);
    }
    groups
}

pub fn edge_layout() -> ZonePackets {
    let edges: [(usize, usize); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
    let symbols = [1u8, 2, 4, 8, 16, 31];
    let mut zones: ZonePackets = std::array::from_fn(|_| Vec::new());
    for (&(left, right), &symbol) in edges.iter().zip(symbols.iter()) {
        zones[left].push(symbol);
        zones[right].push(symbol);
    }
    zones
}

pub fn three_layout() -> ZonePackets {
    let mut zones: ZonePackets = std::array::from_fn(|_| Vec::new());
    for (zone, packets) in zones.iter_mut().enumerate() {
        for quarter in 0..4 {
            if quarter != zone {
                packets.push(1u8 << quarter);
            }
        }
    }
    zones
}

fn insert_basis(basis: &mut [u8; 8], mut value: u8) {
    while value != 0 {
        let bit = value.ilog2() as usize;
        if basis[bit] == 0 {
            basis[bit] = value;
            return;
        }
        value ^= basis[bit];
    }
}

pub fn span_contains(masks: &[u8], target: u8) -> bool {
    let mut basis = [0u8; 8];
    for &mask in masks {
        insert_basis(&mut basis, mask);
    }
    let mut value = target;
    while value != 0 {
        let bit = value.ilog2() as usize;
        if basis[bit] == 0 {
            return false;
        }
        value ^= basis[bit];
    }
    true
}

pub struct Subsets {
    pub min: Option<usize>,
    pub minimal: Vec<Vec<(usize, usize)>>,
    pub checked: u64,
}

pub fn enumerate(zone_packets: &ZonePackets, helpers: &[usize], targets: &[u8]) -> Subsets {
    let mut available = Vec::new();
    for &zone in helpers {
        for (index, &mask) in zone_packets[zone].iter().enumerate() {
            available.push((zone, index, mask));
        }
    }
    let mut min = usize::MAX;
    let mut minimal = Vec::new();
    let mut checked = 0u64;
    for bits in 0..(1usize << available.len()) {
        checked += 1;
        let mut masks = Vec::new();
        let mut selection = Vec::new();
        for (i, &(zone, index, mask)) in available.iter().enumerate() {
            if bits & (1 << i) != 0 {
                masks.push(mask);
                selection.push((zone, index));
            }
        }
        if targets.iter().all(|&target| span_contains(&masks, target)) {
            let size = selection.len();
            if size < min {
                min = size;
                minimal.clear();
                minimal.push(selection);
            } else if size == min {
                minimal.push(selection);
            }
        }
    }
    Subsets {
        min: (min != usize::MAX).then_some(min),
        minimal,
        checked,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoadResult {
    pub reads: usize,
    pub max_load: usize,
    pub tie_choices: u64,
    pub load_vectors: Vec<Vec<usize>>,
}

struct LoadTally {
    best: usize,
    ties: u64,
    vectors: BTreeSet<Vec<usize>>,
}

fn walk_loads(
    choices: &[Vec<Vec<(usize, usize)>>],
    helpers: &[usize],
    depth: usize,
    loads: &mut [usize],
    tally: &mut LoadTally,
) {
    if depth == choices.len() {
        let max_load = loads.iter().copied().max().unwrap_or(0);
        let mut vector = loads.to_vec();
        vector.sort_unstable();
        if max_load < tally.best {
            tally.best = max_load;
            tally.ties = 1;
            tally.vectors.clear();
            tally.vectors.insert(vector);
        } else if max_load == tally.best {
            tally.ties += 1;
            tally.vectors.insert(vector);
        }
        return;
    }
    for selection in &choices[depth] {
        for &(zone, _) in selection {
            let helper = helpers
                .iter()
                .position(|&z| z == zone)
                .expect("helper zone");
            loads[helper] += 1;
        }
        walk_loads(choices, helpers, depth + 1, loads, tally);
        for &(zone, _) in selection {
            let helper = helpers
                .iter()
                .position(|&z| z == zone)
                .expect("helper zone");
            loads[helper] -= 1;
        }
    }
}

pub fn optimal_loads(groups: &[ZonePackets], lost: usize, helpers: &[usize]) -> Option<LoadResult> {
    let mut choices = Vec::with_capacity(groups.len());
    let mut reads = 0usize;
    for group in groups {
        let subsets = enumerate(group, helpers, &group[lost]);
        let min = subsets.min?;
        reads += min;
        choices.push(subsets.minimal);
    }
    let mut loads = vec![0usize; helpers.len()];
    let mut tally = LoadTally {
        best: usize::MAX,
        ties: 0,
        vectors: BTreeSet::new(),
    };
    walk_loads(&choices, helpers, 0, &mut loads, &mut tally);
    Some(LoadResult {
        reads,
        max_load: tally.best,
        tie_choices: tally.ties,
        load_vectors: tally.vectors.into_iter().collect(),
    })
}

pub fn truth_table_bit(variable: usize) -> u8 {
    let mut table = 0u8;
    for row in 0u8..8 {
        if (usize::from(row) >> variable) & 1 != 0 {
            table |= 1u8 << row;
        }
    }
    table
}

pub fn packet_byte(mask: u8, basis: &[u8; 3]) -> u8 {
    basis.iter().enumerate().fold(0u8, |acc, (i, &value)| {
        if mask & (1u8 << i) != 0 {
            acc ^ value
        } else {
            acc
        }
    })
}

pub fn reconstruct_byte(selected_masks: &[u8], target_mask: u8, basis: &[u8; 3]) -> Option<u8> {
    for bits in 0..(1usize << selected_masks.len()) {
        let (mut mask, mut value) = (0u8, 0u8);
        for (i, &packet_mask) in selected_masks.iter().enumerate() {
            if bits & (1usize << i) != 0 {
                mask ^= packet_mask;
                value ^= packet_byte(packet_mask, basis);
            }
        }
        if mask == target_mask {
            return Some(value);
        }
    }
    None
}
