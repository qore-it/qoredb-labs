//! The online operator never sees these future weights or relocates a shard.
use super::*;

type Links = [u64; 24];
const STEP_LIMIT: usize = 64;

pub(super) fn floor(total: u64, largest: u64) -> u64 {
    // Twice the matching pair loads plus the opposite pair loads cover every other piece at least three times.
    total
        .div_ceil(4)
        .max(largest)
        .max((total + 3 * largest).div_ceil(6))
}

pub(super) fn parity_floor(pieces: &[u64]) -> u64 {
    let mut sorted = pieces.to_vec();
    sorted.sort_unstable_by(|a, b| b.cmp(a));
    let mut other = 0;
    let mut best = u64::MAX;
    // Only the complementary row can avoid sharing a link with the largest piece.
    for h in sorted.iter().skip(1).copied().chain([0]) {
        best = best.min(other.max(sorted[0] + h));
        other += h;
    }
    best.max(floor(pieces.iter().sum(), sorted[0]))
}

fn edges(mask: u8) -> [usize; 6] {
    let b = |g: usize| usize::from(mask >> g & 1);
    [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)].map(|(a, c)| 2 * b(a) + b(c))
}

fn add(mut sums: Links, mask: u8, n: u64) -> Links {
    for (i, slot) in edges(mask).into_iter().enumerate() {
        sums[4 * i + slot] += n;
    }
    sums
}

fn remove(mut sums: Links, mask: u8, n: u64) -> Links {
    for (i, slot) in edges(mask).into_iter().enumerate() {
        sums[4 * i + slot] -= n;
    }
    sums
}

fn score(mut sums: Links) -> Links {
    sums.sort_unstable_by(|a, b| b.cmp(a));
    sums
}

#[derive(Clone, Copy)]
enum Edit {
    Move(usize, u8),
    Swap(usize, usize),
}

struct Plan {
    masks: Vec<u8>,
    links: Links,
    changes: usize,
}

fn assign(sizes: &[u64]) -> Plan {
    let mut order = (0..sizes.len()).collect::<Vec<_>>();
    order.sort_by_key(|&i| (std::cmp::Reverse(sizes[i]), i));
    let mut masks = vec![0; order.len()];
    let mut links = [0; 24];
    for &i in &order {
        let mask = (0..16)
            .min_by_key(|&m| score(add(links, m, sizes[i])))
            .expect("sixteen patterns");
        masks[i] = mask;
        links = add(links, mask, sizes[i]);
    }
    let mut changes = 0;
    while changes < STEP_LIMIT {
        let mut best = score(links);
        let mut choice = None;
        let mut consider = |trial, edit| {
            let rank = score(trial);
            if rank < best {
                best = rank;
                choice = Some((trial, edit));
            }
        };
        for (at, &i) in order.iter().enumerate() {
            let without = remove(links, masks[i], sizes[i]);
            for mask in 0..16 {
                consider(add(without, mask, sizes[i]), Edit::Move(i, mask));
            }
            for &j in &order[..at] {
                if masks[j] == masks[i] || sizes[i] == sizes[j] {
                    continue;
                }
                let pair = remove(without, masks[j], sizes[j]);
                let trial = add(add(pair, masks[j], sizes[i]), masks[i], sizes[j]);
                consider(trial, Edit::Swap(i, j));
            }
        }
        let Some((next, edit)) = choice else {
            break;
        };
        match edit {
            Edit::Move(i, m) => masks[i] = m,
            Edit::Swap(i, j) => masks.swap(i, j),
        }
        links = next;
        changes += 1;
    }
    Plan {
        masks,
        links,
        changes,
    }
}

fn verify(sizes: &[u64], plan: &Plan) -> Result<u64> {
    ensure(
        sizes.len() == plan.masks.len() && plan.masks.iter().all(|&m| m < 16),
        "incomplete offline slot assignment",
    )?;
    let mut links = [[0u64; 8]; 8];
    for (&n, &m) in sizes.iter().zip(&plan.masks) {
        let slots: [usize; 4] = std::array::from_fn(|g| 2 * g + usize::from(m >> g & 1));
        for i in slots {
            for j in slots {
                if i != j {
                    links[i][j] += n;
                }
            }
        }
    }
    let mut at = 0;
    for a in 0..4 {
        for b in a + 1..4 {
            for x in 0..2 {
                for y in 0..2 {
                    ensure(
                        plan.links[at] == links[2 * a + x][2 * b + y],
                        "offline flow verification failed",
                    )?;
                    at += 1;
                }
            }
        }
    }
    Ok(links.into_iter().flatten().max().unwrap_or(0))
}

pub(super) fn witness(sizes: &[u64], logical: u64, budget: &limits::Budget) -> Result<Value> {
    let plan = assign(sizes);
    let peak = verify(sizes, &plan)?;
    Ok(
        json!({"peak_bytes":peak,"peak_bps":budget.link_rate(peak,logical)?,
        "masks":plan.masks,"changes":plan.changes,"change_limit":STEP_LIMIT,"optimality_proven":false}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_verified_four_bit_assignment_crosses_an_impossible_parity_limit() {
        let sizes = [
            8563, 2538, 2030, 1524, 1023, 1523, 2538, 1021, 16643, 2026, 2539, 1525, 2031, 4558,
            1527, 2030, 8562, 1016, 2537,
        ];
        assert_eq!(parity_floor(&sizes), 21201);
        assert_eq!(floor(sizes.iter().sum(), 16643), 19281);
        let mut p = assign(&sizes);
        assert_eq!(verify(&sizes, &p).unwrap(), 20192);
        assert!(p.changes > 0 && p.changes < STEP_LIMIT);
        p.masks[0] ^= 1;
        assert!(verify(&sizes, &p).is_err());
        p.masks.pop();
        assert!(verify(&sizes, &p).is_err());
    }

    #[test]
    fn every_pattern_covers_the_required_matching_or_opposite_pairs() {
        for mask in 0..16u8 {
            let cost = edges(mask)
                .map(|slot| match slot {
                    0 => 2,
                    3 => 1,
                    _ => 0,
                })
                .iter()
                .sum::<u64>();
            if mask == 0 {
                assert_eq!(cost, 12);
            } else {
                assert!(cost >= 3);
            }
        }
    }

    #[test]
    fn every_small_parity_assignment_respects_the_floor() {
        let cases = [1, 3, 8, 12, 21];
        for n in 1..=cases.len() {
            let sizes = &cases[..n];
            let bound = parity_floor(sizes);
            for bits in 0..1usize << (3 * n) {
                let mut links = [0; 24];
                for (i, &h) in sizes.iter().enumerate() {
                    let b = ((bits >> (i * 3)) & 7) as u8;
                    links = add(links, b | (((b.count_ones() % 2) as u8) << 3), h);
                }
                assert!(links.into_iter().max().unwrap() >= bound);
            }
        }
    }
}
