//! Independent replay: reprice all links of each trial directly from its mask histogram.
use super::*;
use qoredb_goals::GoalError;

pub(crate) const LIMIT_RANGES: usize = 9;

#[derive(Default, Clone, Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Plan {
    pub masks: Vec<u8>,
    pub loads: [u64; 16],
    pub slot_bytes: [u64; 8],
    pub links: [[u64; 8]; 8],
    pub peak: u64,
    pub odd: u64,
    pub edits: u64,
    #[serde(skip)]
    pub decisions: Vec<u64>,
}

fn slots(mask: u8) -> [usize; 4] {
    std::array::from_fn(|i| i * 2 + usize::from((mask >> i) & 1))
}

pub(crate) fn roles(name: &str, mask: u8) -> Result<[usize; 4]> {
    let high = name
        .get(..2)
        .and_then(|s| u8::from_str_radix(s, 16).ok())
        .ok_or_else(|| GoalError::Invalid("bad object digest prefix".into()))?;
    let s = slots(mask);
    Ok(std::array::from_fn(|i| s[(usize::from(high) + i) % 4]))
}

fn rank(bins: &[u64; 16]) -> [u64; 24] {
    let mut costs = [0; 24];
    for (mask, &n) in bins.iter().enumerate() {
        if n == 0 {
            continue;
        }
        let mut k = 0;
        for g in 0..3 {
            for h in g + 1..4 {
                costs[k + ((mask >> g) & 1) * 2 + ((mask >> h) & 1)] += n;
                k += 4;
            }
        }
    }
    costs.sort_unstable_by(|a, b| b.cmp(a));
    costs
}

fn cheapest(bins: &[u64; 16], bytes: u64, by_load: bool) -> usize {
    (0..16)
        .min_by_key(|&k| {
            let mut next = *bins;
            next[k] += bytes;
            (rank(&next), if by_load { bins[k] } else { 0 }, k)
        })
        .expect("all masks")
}

fn pick(base: [u64; 16], sizes: &[u64]) -> (u8, u64) {
    let mut greedy = base;
    let mut first = 0;
    for (i, &n) in sizes.iter().enumerate() {
        let mask = cheapest(&greedy, n, true);
        if i == 0 {
            first = mask as u8;
        }
        greedy[mask] += n;
    }
    if sizes.len() == 1 {
        return (first, 0);
    }
    let mut order = (0..sizes.len()).collect::<Vec<_>>();
    order.sort_by_key(|&i| std::cmp::Reverse(sizes[i]));
    let mut masks = [0; LIMIT_RANGES];
    let mut current = base;
    for &i in &order {
        let m = cheapest(&current, sizes[i], false);
        current[m] += sizes[i];
        masks[i] = m;
    }
    let mut edits = 0;
    for _ in 0..32 {
        let mut best = rank(&current);
        let mut edit = None;
        for (k, &i) in order.iter().enumerate() {
            let candidates = (0..16)
                .map(|m| (m, None))
                .chain(order[..k].iter().map(|&j| (masks[j], Some(j))));
            for (m, swap) in candidates {
                if m == masks[i] {
                    continue;
                }
                let mut trial = current;
                trial[masks[i]] -= sizes[i];
                trial[m] += sizes[i];
                if let Some(j) = swap {
                    trial[m] -= sizes[j];
                    trial[masks[i]] += sizes[j];
                }
                let score = rank(&trial);
                if score < best {
                    best = score;
                    edit = Some((trial, i, m, swap));
                }
            }
        }
        let Some((next, i, m, j)) = edit else {
            break;
        };
        if let Some(j) = j {
            masks[j] = masks[i];
        }
        masks[i] = m;
        current = next;
        edits += 1;
    }
    (
        if rank(&current) < rank(&greedy) {
            masks[0] as u8
        } else {
            first
        },
        edits,
    )
}

pub(crate) fn replay(mode: &str, lengths: &[u64], widths: &[u8]) -> Result<Plan> {
    let limit = match mode {
        "online" => 1,
        "window" => LIMIT_RANGES,
        _ => return Err(GoalError::Invalid("expected online or window mode".into())),
    };
    ensure(
        lengths.len() == widths.len()
            && lengths.len() <= 4096
            && lengths.iter().all(|n| (1..=LIMIT).contains(n)),
        "invalid coded planning lengths",
    )?;
    let sizes: Vec<_> = lengths.iter().map(|n| n.div_ceil(2)).collect();
    let mut p = Plan::default();
    let mut end = 0;
    for (i, &n) in lengths.iter().enumerate() {
        let width = usize::from(widths[i]);
        ensure(
            (1..=limit).contains(&width) && i + width <= sizes.len() && i + width >= end,
            "invalid, incomplete or rewound sealed horizon",
        )?;
        end = i + width;
        let (mask, edits) = pick(p.loads, &sizes[i..end]);
        p.edits += edits;
        p.decisions.push(edits);
        p.odd += n % 2;
        p.masks.push(mask);
        p.loads[usize::from(mask)] += sizes[i];
        let assigned = slots(mask);
        for a in assigned {
            p.slot_bytes[a] += sizes[i];
            for b in assigned {
                if a != b {
                    p.links[a][b] += sizes[i];
                    p.peak = p.peak.max(p.links[a][b]);
                }
            }
        }
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_visibility_no_advantage() {
        let lengths = [128, 765, 981, 456, 93, 73];
        assert_eq!(
            replay("online", &lengths, &[1; 6]).unwrap(),
            replay("window", &lengths, &[1; 6]).unwrap()
        );
        for bad in [
            [0, 1, 1, 1, 1, 1],
            [3, 1, 1, 1, 1, 1],
            [1, 1, 1, 1, 1, 2],
            [10, 1, 1, 1, 1, 1],
        ] {
            assert!(replay("window", &lengths, &bad).is_err());
        }
        assert!(replay("window", &[u64::MAX], &[1]).is_err());
        assert!(replay("online", &lengths, &[2, 1, 1, 1, 1, 1]).is_err());
    }

    #[test]
    fn the_same_nineteen_weights_distinguish_one_and_nine() {
        let lengths = [
            8563, 2538, 2030, 1524, 1023, 1523, 2538, 1021, 16643, 2026, 2539, 1525, 2031, 4558,
            1527, 2030, 8562, 1016, 2537,
        ]
        .map(|h| 2 * h);
        let widths: [u8; 19] = std::array::from_fn(|i| (19 - i).min(9) as u8);
        let p = replay("window", &lengths, &widths).unwrap();
        assert_eq!(p.peak, 20194);
        assert_eq!(
            p.masks,
            [
                7, 11, 11, 11, 13, 14, 14, 12, 0, 3, 10, 3, 6, 14, 11, 5, 13, 4, 9
            ]
        );
        assert_eq!(replay("online", &lengths, &[1; 19]).unwrap().peak, 23243);
    }
}
