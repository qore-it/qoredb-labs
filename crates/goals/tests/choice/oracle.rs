use std::collections::HashMap;

use qoredb_goals::tournament::choice::Loss;

pub const SURVIVORS: [u8; 3] = [3, 5, 6];

pub fn canonical_partitions() -> Vec<[u8; 4]> {
    fn build(position: usize, current: &mut [u8; 4], next: u8, out: &mut Vec<[u8; 4]>) {
        if position == 4 {
            out.push(*current);
            return;
        }
        for label in 0..=next {
            current[position] = label;
            build(position + 1, current, next.max(label + 1), out);
        }
    }

    let mut out = Vec::new();
    let mut current = [0u8; 4];
    build(1, &mut current, 1, &mut out);
    out
}

pub fn is_canonical(channel: [u8; 4]) -> bool {
    let mut next = 0u8;
    for value in channel {
        if value > next {
            return false;
        }
        next = next.max(value + 1);
    }
    true
}

pub fn alphabet(channel: &[u8; 4]) -> usize {
    channel.iter().copied().max().unwrap_or(0) as usize + 1
}

pub fn expected_bits(alphabet: usize) -> u8 {
    if alphabet <= 1 {
        0
    } else {
        (usize::BITS - (alphabet - 1).leading_zeros()) as u8
    }
}

pub fn storage_masks(loss: Loss, survivors: u8) -> &'static [u8] {
    match loss {
        Loss::Paired => match survivors {
            3 => &[3],
            5 => &[5],
            6 => &[6],
            _ => &[],
        },
        Loss::Independent => &[3, 5, 6],
        Loss::Blackout => &[0],
    }
}

pub fn pair_index(i: usize, j: usize) -> u32 {
    debug_assert!(j < i && i < 8);
    (i * (i - 1) / 2 + j) as u32
}

pub fn channel_edges(layout: [[u8; 4]; 3], ready: u8, loss: Loss, voter: usize) -> u64 {
    let mut edges = 0u64;
    for survivors in SURVIVORS {
        if survivors & (1 << voter) == 0 {
            continue;
        }
        for &stores in storage_masks(loss, survivors) {
            let visible = ready & stores;
            for i in 1..4usize {
                for j in 0..i {
                    let identical = (0..3usize).all(|site| {
                        visible & (1 << site) == 0 || layout[site][i] == layout[site][j]
                    });
                    if identical {
                        edges |= 1u64 << pair_index(i, j);
                    }
                }
            }
        }
    }
    edges
}

pub fn allowed_visible_masks(ready: u8, loss: Loss, voter: usize) -> Vec<u8> {
    let mut seen = [false; 8];
    let mut out = Vec::new();
    for survivors in SURVIVORS {
        if survivors & (1 << voter) == 0 {
            continue;
        }
        for &stores in storage_masks(loss, survivors) {
            let visible = ready & stores;
            if !seen[visible as usize] {
                seen[visible as usize] = true;
                out.push(visible);
            }
        }
    }
    out
}

fn observation_value(layout: [[u8; 4]; 3], visible: u8, state: usize) -> u8 {
    let mut value = 0u8;
    let mut radix = 1u8;
    for (site, table) in layout.iter().enumerate() {
        if visible & (1 << site) != 0 {
            value += table[state] * radix;
            radix *= 4;
        }
    }
    value
}

pub fn observation_rows(layout: [[u8; 4]; 3], ready: u8, loss: Loss, voter: usize) -> Vec<Vec<u8>> {
    let mut rows = Vec::new();
    for survivors in SURVIVORS {
        if survivors & (1 << voter) == 0 {
            continue;
        }
        for &stores in storage_masks(loss, survivors) {
            let visible = ready & stores;
            let row = (0..4usize)
                .map(|state| observation_value(layout, visible, state))
                .collect();
            rows.push(row);
        }
    }
    rows
}

pub struct ChannelCache {
    partitions: Vec<[u8; 4]>,
    memo: [Option<usize>; 64],
}

impl ChannelCache {
    pub fn new(partitions: Vec<[u8; 4]>) -> Self {
        Self {
            partitions,
            memo: [None; 64],
        }
    }

    pub fn chromatic4(&mut self, edges: u64) -> usize {
        assert!(edges < 64, "four-vertex graph mask out of range");
        let key = edges as usize;
        if let Some(value) = self.memo[key] {
            return value;
        }
        let mut best = 4;
        for partition in &self.partitions {
            let labels = partition.iter().copied().max().unwrap_or(0) as usize + 1;
            if labels >= best {
                continue;
            }
            if is_coloring(partition, edges) {
                best = labels;
            }
        }
        self.memo[key] = Some(best);
        best
    }
}

pub fn is_coloring(channel: &[u8; 4], edges: u64) -> bool {
    for i in 1..4usize {
        for j in 0..i {
            if edges & (1u64 << pair_index(i, j)) != 0 && channel[i] == channel[j] {
                return false;
            }
        }
    }
    true
}

pub type ChromaticCache = HashMap<(usize, u64), usize>;

pub fn chromatic(num: usize, edges: u64, cache: &mut ChromaticCache) -> usize {
    assert!((1..=8).contains(&num), "history count out of range");
    let pairs = num * (num - 1) / 2;
    let edges = edges & ((1u64 << pairs) - 1);
    if let Some(&value) = cache.get(&(num, edges)) {
        return value;
    }

    fn can_color(
        num: usize,
        edges: u64,
        limit: usize,
        vertex: usize,
        colors: &mut [u8; 8],
        used: usize,
    ) -> bool {
        if vertex == num {
            return true;
        }
        let mut banned = 0u32;
        for (other, &other_color) in colors.iter().enumerate().take(vertex) {
            if edges & (1u64 << pair_index(vertex, other)) != 0 {
                banned |= 1u32 << other_color;
            }
        }
        for color in 0..limit.min(used + 1) {
            if banned & (1u32 << color) == 0 {
                colors[vertex] = color as u8;
                if can_color(num, edges, limit, vertex + 1, colors, used.max(color + 1)) {
                    return true;
                }
            }
        }
        false
    }

    let mut answer = num;
    for limit in 1..=num {
        let mut colors = [0u8; 8];
        if can_color(num, edges, limit, 0, &mut colors, 0) {
            answer = limit;
            break;
        }
    }
    cache.insert((num, edges), answer);
    answer
}

pub fn induced_edges(target: &[u8], observations: &[Vec<u8>]) -> u64 {
    let num = target.len();
    assert!((1..=8).contains(&num));
    let mut edges = 0u64;
    for i in 1..num {
        for j in 0..i {
            if target[i] != target[j] && observations.iter().any(|row| row[i] == row[j]) {
                edges |= 1u64 << pair_index(i, j);
            }
        }
    }
    edges
}

pub fn canonical_labels(labels: &[u8]) -> bool {
    let mut next = 0u8;
    for &label in labels {
        if label > next {
            return false;
        }
        next = next.max(label + 1);
    }
    true
}

pub fn label_alphabet(labels: &[u8]) -> usize {
    labels.iter().copied().max().unwrap_or(0) as usize + 1
}

pub fn decode_expect(
    vote: &[u8; 4],
    layout: [[u8; 4]; 3],
    symbol: u8,
    fragments: [Option<u8>; 3],
) -> Result<u8, ()> {
    let mut found = None;
    for state in 0..4usize {
        let matches = vote[state] == symbol
            && (0..3usize)
                .all(|site| fragments[site].is_none_or(|value| layout[site][state] == value));
        if matches {
            if found.is_some() {
                return Err(());
            }
            found = Some(state as u8);
        }
    }
    found.ok_or(())
}

pub fn fragments_for(layout: [[u8; 4]; 3], subset: u8, state: u8) -> [Option<u8>; 3] {
    std::array::from_fn(|site| {
        if subset & (1 << site) != 0 {
            Some(layout[site][state as usize])
        } else {
            None
        }
    })
}
