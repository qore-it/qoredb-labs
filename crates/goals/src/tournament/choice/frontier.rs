use super::{
    channels::{alphabet, observations, width},
    *,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Candidate {
    pub layout: Layout,
    pub largest: [u8; 4],
    pub total: [u8; 4],
    pub offered: u8,
}

fn partitions() -> Vec<Four> {
    let mut answer = vec![];
    for b in 0..=1 {
        for c in 0..=b + 1 {
            for d in 0..=b.max(c) + 1 {
                answer.push([0, b, c, d]);
            }
        }
    }
    answer
}

pub(super) fn sources(loss: Loss, ready: u8, voter: usize) -> Vec<u8> {
    [3, 5, 6]
        .into_iter()
        .filter(|&s| s & (1 << voter) != 0)
        .flat_map(|s| loss.storage(s))
        .map(|s| s & ready)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Check joint encoders too: hiding an order bit in the payload must not beat the bound.
fn joint(layout: Layout, masks: &[u8], channel: Four) -> Result<u8> {
    let visible = masks
        .iter()
        .map(|&m| {
            (0..8)
                .map(|x| {
                    layout
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| m & (1 << i) != 0)
                        .fold(0, |tag, (_, site)| tag * 4 + site[x % 4])
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let labels = distinguish(&[0, 1, 2, 3, 4, 5, 6, 7], &visible)?;
    let size = 1 + labels.iter().max().copied().unwrap_or_default();
    ensure(
        size == 2 * alphabet(channel),
        "order changed residual bound",
    )?;
    Ok(size)
}

fn check_paths(e: Encoding, loss: Loss, v: usize, seen: &mut BTreeMap<Four, u8>) -> Result<()> {
    let masks = sources(loss, e.ready, v);
    let edges = observations(e.layout, e.ready, loss, v);
    if let std::collections::btree_map::Entry::Vacant(slot) = seen.entry(edges) {
        slot.insert(joint(e.layout, &masks, e.vote[v])?);
    }
    for mask in masks {
        for x in 0..4 {
            let evidence =
                std::array::from_fn(|i| (mask & (1 << i) != 0).then_some(e.layout[i][x]));
            ensure(
                e.decode(v, e.vote[v][x], evidence)? == x as u8,
                "generated vote is not decodable",
            )?;
        }
    }
    Ok(())
}

fn enumerate(loss: Loss) -> Result<(Vec<Candidate>, usize)> {
    let available = partitions();
    let mut seen = BTreeMap::new();
    let mut table = Vec::new();
    for &a in &available {
        for &b in &available {
            for &c in &available {
                let layout = [a, b, c];
                let mut largest = [0; 4];
                let mut total = [0; 4];
                for mask in 0..8 {
                    let e = synthesize(layout, mask, loss)?;
                    for voter in 0..3 {
                        check_paths(e, loss, voter, &mut seen)?;
                    }
                    let n = mask.count_ones() as usize;
                    largest[n] = largest[n].max(*e.bits.iter().max().unwrap());
                    total[n] = total[n].max(e.bits.iter().sum());
                }
                table.push(Candidate {
                    layout,
                    largest,
                    total,
                    offered: layout.map(width).iter().sum(),
                });
            }
        }
    }
    ensure(table.len() == 3375, "missing placements")?;
    Ok((table, seen.len()))
}

fn eligible(c: &Candidate, cap: u8) -> bool {
    c.layout.into_iter().all(|s| width(s) <= cap)
}

fn choose(table: &[Candidate], cap: u8) -> Result<(Candidate, Value)> {
    let within = table.iter().filter(|c| eligible(c, cap));
    let mut lower = [u8::MAX; 4];
    for c in within.clone() {
        for (bound, cost) in lower.iter_mut().zip(c.largest) {
            *bound = (*bound).min(cost);
        }
    }
    let optimal = within.clone().filter(|c| c.largest == lower);
    let chosen = optimal
        .clone()
        .min_by_key(|c| (c.offered, c.total, c.layout))
        .copied()
        .ok_or_else(|| {
            GoalError::Invalid("no single placement attains all pointwise bounds".into())
        })?;
    Ok((
        chosen,
        json!({"cap":cap,"placements":within.count(),"simultaneous":optimal.count(),
        "pointwise":lower,"chosen":chosen}),
    ))
}

fn witness(loss: Loss, layout: Layout) -> Result<Value> {
    let mut rows = vec![];
    for ready in 0..8 {
        let enc = synthesize(layout, ready, loss)?;
        let mut cuts = vec![];
        for (voter, labels) in enc.vote.iter().enumerate() {
            let masks = sources(loss, ready, voter);
            for a in 0..4 {
                for b in a + 1..4 {
                    if let Some(mask) = masks.iter().find(|&&m| {
                        layout
                            .iter()
                            .enumerate()
                            .all(|(i, s)| m & (1 << i) == 0 || s[a] == s[b])
                    }) {
                        ensure(labels[a] != labels[b], "missing vote distinction")?;
                        cuts.push([voter as u8, *mask, a as u8, b as u8]);
                    }
                }
            }
        }
        rows.push(json!({"encoding":enc,"indistinguishable_without_vote":cuts}));
    }
    Ok(Value::Array(rows))
}

pub(super) fn solve() -> Result<(Value, Layout)> {
    let mut cases = vec![];
    let mut stripe = None;
    for loss in Loss::ALL {
        let (table, patterns) = enumerate(loss)?;
        let mut levels = vec![];
        for cap in 0..=2 {
            let (selected, mut report) = choose(&table, cap)?;
            report["coverage"] = witness(loss, selected.layout)?;
            if loss == Loss::Independent && cap == 1 {
                stripe = Some(selected.layout);
            }
            levels.push(report);
        }
        cases.push(
            json!({"loss":loss,"layouts":table.len(),"collision_patterns":patterns,
            "frontier":levels,"inventory_sha256":digest_of(&table)?}),
        );
    }
    let stripe =
        stripe.ok_or_else(|| GoalError::Invalid("missing partial-delivery result".into()))?;
    Ok((Value::Array(cases), stripe))
}

/// All four-state placements, their exact pointwise bounds and common witnesses.
pub fn frontier() -> Result<Value> {
    solve().map(|r| r.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn variable_coverage_fixed_sender() {
        let (output, layout) = solve().unwrap();
        for n in 0..2 {
            assert_eq!(output[n]["frontier"][0]["pointwise"], json!([2, 2, 2, 2]));
            assert_eq!(output[n]["frontier"][1]["pointwise"], json!([2, 2, 1, 0]));
            assert_eq!(output[n]["frontier"][2]["pointwise"], json!([2, 2, 0, 0]));
        }
        assert_eq!(output[2]["frontier"][2]["pointwise"], json!([2, 2, 2, 2]));
        let paired = synthesize(layout, 1, Loss::Paired).unwrap();
        let independent = synthesize(layout, 1, Loss::Independent).unwrap();
        assert_eq!(paired.bits, [1, 2, 2]);
        assert_eq!(independent.bits, [2; 3]);
        println!("{output}");
    }
}
