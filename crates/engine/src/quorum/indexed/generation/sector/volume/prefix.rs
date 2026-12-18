//! Exact time membership in complete volumes, with OR summaries for groups of 64.
use super::*;

type Mask = [u32; 256];
const FANOUT: usize = 64;

pub(super) struct Prefix {
    pub min: i32,
    levels: Vec<Level>,
}

#[derive(Default)]
struct Level {
    bytes: Vec<u8>,
    offsets: Vec<usize>,
}

impl Level {
    fn add(&mut self, mask: &Mask) {
        self.offsets.push(self.bytes.len());
        let mut bits = [0u8; 32];
        for (i, &v) in mask.iter().enumerate() {
            if v != 0 {
                bits[i / 8] |= 1 << (i % 8);
            }
        }
        self.bytes.extend(bits);
        for &v in mask.iter().filter(|&&v| v != 0) {
            self.bytes.extend(v.to_le_bytes());
        }
    }

    fn node(&self, i: usize) -> &[u8] {
        &self.bytes[self.offsets[i]..self.offsets.get(i + 1).copied().unwrap_or(self.bytes.len())]
    }

    fn mask(&self, i: usize, key: u8) -> u32 {
        let node = self.node(i);
        let byte = key as usize / 8;
        let bit = 1 << (key % 8);
        if node[byte] & bit == 0 {
            return 0;
        }
        let rank = node[..byte].iter().map(|b| b.count_ones()).sum::<u32>()
            + (node[byte] & (bit - 1)).count_ones();
        let at = 32 + 4 * rank as usize;
        u32::from_le_bytes(node[at..at + 4].try_into().expect("mask"))
    }
}

impl Prefix {
    pub fn build(sets: &[BTreeSet<(u8, i32)>]) -> Option<Self> {
        let min = sets.iter().flatten().map(|&(_, time)| time).min()?;
        let mut masks = Vec::with_capacity(sets.len());
        for set in sets {
            let mut mask = [0u32; 256];
            for &(key, time) in set {
                mask[key as usize] |= 1u32.checked_shl(time.abs_diff(min))?;
            }
            masks.push(mask);
        }
        let mut levels = vec![];
        loop {
            let mut level = Level::default();
            for mask in &masks {
                level.add(mask);
            }
            levels.push(level);
            if masks.len() <= FANOUT {
                break;
            }
            masks = masks
                .chunks(FANOUT)
                .map(|chunk| {
                    let mut union = [0u32; 256];
                    for m in chunk {
                        for (x, &bits) in union.iter_mut().zip(m) {
                            *x |= bits;
                        }
                    }
                    union
                })
                .collect();
        }
        Some(Self { min, levels })
    }

    pub fn leaf(&self, i: usize) -> &[u8] {
        self.levels[0].node(i)
    }

    // Cover [0,end) with aligned nodes. Descend the last node containing the best time.
    pub fn best(&self, end: usize, key: u8, select: Select) -> Option<(i64, usize)> {
        let filter = match select {
            Select::Latest => u32::MAX,
            Select::Effective(t) if t >= i64::from(self.min) => {
                let delta = t.saturating_sub(self.min.into()).min(31) as u32;
                u32::MAX >> (31 - delta)
            }
            _ => return None,
        };
        let mut prior = None;
        let mut n = end;
        let mut width = 1;
        for (level, table) in self.levels.iter().enumerate() {
            let start = if level + 1 == self.levels.len() {
                0
            } else {
                n / FANOUT * FANOUT
            };
            for i in start..n {
                let bits = table.mask(i, key) & filter;
                if bits == 0 {
                    continue;
                }
                let rank = if select == Select::Latest {
                    0
                } else {
                    self.min as i64 + 31 - i64::from(bits.leading_zeros())
                };
                let entry = (rank, i * width, level, i);
                prior = Some(prior.map_or(entry, |old| entry.max(old)));
            }
            n /= FANOUT;
            width *= FANOUT;
        }
        let (rank, _, level, mut node) = prior?;
        let wanted = if select == Select::Latest {
            u32::MAX
        } else {
            1u32 << (rank - self.min as i64)
        };
        for child in self.levels[..level].iter().rev() {
            node = (node * FANOUT..(node + 1) * FANOUT)
                .rev()
                .find(|&i| child.mask(i, key) & wanted != 0)
                .expect("complete aggregate has a matching child");
        }
        Some((rank, node))
    }
}

#[test]
fn summary_descent_matches_full_search_at_partial_group_boundaries() {
    let sets = (0..4101i32)
        .map(|i| BTreeSet::from([((i % 9) as u8, i % 32 - 16), (100, -16)]))
        .collect::<Vec<_>>();
    let tree = Prefix::build(&sets).unwrap();
    for end in [0, 1, 63, 64, 65, 128, 2047, 4095, 4096, 4097, 4101] {
        for key in [0, 3, 8, 99, 100] {
            for sel in [
                Select::Latest,
                Select::Effective(i64::MIN),
                Select::Effective(-9),
                Select::Effective(14),
                Select::Effective(i64::MAX),
            ] {
                let expected = sets[..end]
                    .iter()
                    .enumerate()
                    .flat_map(|(i, set)| {
                        set.iter().filter_map(move |&(k, t)| {
                            if k != key {
                                return None;
                            }
                            match sel {
                                Select::Latest => Some((0, i)),
                                Select::Effective(at) if t as i64 <= at => Some((t as i64, i)),
                                _ => None,
                            }
                        })
                    })
                    .max();
                assert_eq!(tree.best(end, key, sel), expected);
            }
        }
    }
    assert!(Prefix::build(&[BTreeSet::from([(0, i32::MIN), (2, i32::MAX)])]).is_none());
}
