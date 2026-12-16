use super::*;

fn edge(parent: usize, gain: u64, cost: u64) -> Option<Link> {
    Some(Link {
        parent,
        gain,
        cost,
        hits: u64::from(cost > 0),
        delta: Vec::new(),
    })
}

fn oracle(edges: &[Option<Link>], weighted: bool) -> (u64, u64, u64) {
    let mut best = (0, 0, u64::MAX);
    'trial: for mask in 0..1u64 << edges.len() {
        let mut used = 0;
        let (mut score, mut saved) = (0, 0);
        for (i, link) in edges.iter().enumerate() {
            if mask & (1 << i) == 0 {
                continue;
            }
            let Some(link) = link else {
                continue 'trial;
            };
            let pair = (1 << i) | (1 << link.parent);
            if used & pair != 0 {
                continue 'trial;
            }
            used |= pair;
            saved += link.gain;
            score += 8 * link.gain;
            if weighted {
                score -= link.cost.min(link.gain);
            }
        }
        best = best.max((score, saved, !mask));
    }
    (best.0, best.1, !best.2)
}

#[test]
fn exhaustive_matchings_agree_across_gaps_ties_and_interleaved_keys() {
    for stride in 1..=3 {
        for seed in 0..4096 {
            let mut edges: Vec<Option<Link>> = (0..stride).map(|_| None).collect();
            for i in 0..6 {
                edges.push(match (seed >> (2 * i)) & 3 {
                    0 => None,
                    1 => edge(i, 100, 0),
                    2 => edge(i, 101, 200),
                    _ => edge(i, 200, 20),
                });
            }
            let (_, optimum, _) = oracle(&edges, false);
            for weighted in [false, true] {
                let (score, saved, want) = oracle(&edges, weighted);
                let got = matching(&edges, weighted)
                    .unwrap()
                    .into_iter()
                    .enumerate()
                    .fold(0u64, |v, (i, b)| v | (u64::from(b) << i));
                assert_eq!(got, want, "stride={stride} seed={seed} weighted={weighted}");
                assert!(8 * saved >= score && score >= 7 * optimum);
            }
        }
    }
}

#[test]
fn only_disjoint_paths_can_be_planned() {
    for broken in [
        vec![edge(0, 10, 1)],
        vec![None, edge(2, 10, 0)],
        vec![None, edge(0, 10, 0), edge(0, 20, 0)],
    ] {
        assert!(matching(&broken, true).is_err());
    }
    let mut long = vec![None];
    for i in 0..255 {
        long.push(edge(i, 100, 0));
    }
    let matched = matching(&long, true).unwrap();
    assert_eq!(matched.iter().filter(|&&b| b).count(), 128);
    assert!(!matched.windows(2).any(|w| w[0] && w[1]));
}

#[test]
fn storage_guard_caps_even_a_saturated_hotspot() {
    let forced = vec![None, edge(0, 1000, u64::MAX), edge(1, 874, 0)];
    assert_eq!(matching(&forced, true).unwrap(), [false, true, false]);
    let equal = vec![None, edge(0, 1000, u64::MAX), edge(1, 875, 0)];
    assert_eq!(matching(&equal, true).unwrap(), [false, true, false]);
    let better = vec![None, edge(0, 1000, u64::MAX), edge(1, 876, 0)];
    assert_eq!(matching(&better, true).unwrap(), [false, false, true]);
}
