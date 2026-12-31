//! Pure-hindsight Skein charges for the four physical triple cuts.

use std::collections::BTreeSet;

/// Reporting order: 3, 1+2, 2+1, 1+1+1.
const CUTS: [&[(usize, usize)]; 4] = [
    &[(0, 3)],
    &[(0, 1), (1, 3)],
    &[(0, 2), (2, 3)],
    &[(0, 1), (1, 2), (2, 3)],
];
const DECISIONS_PER_TRIPLE: usize = 3;
const MAX_WINDOW_DECISIONS: usize = 8;
const COPIES_AND_CHECKS: u64 = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::next) struct Report {
    pub reads: [u64; 4],
    pub calls: [u64; 4],
    pub publish: [u64; 4],
    pub relaxed: u64,
    pub strict: u64,
    pub relaxed_parts: [u64; 4],
    pub legal: u64,
    pub illegal: u64,
    pub joins: u64,
}

/// Charge the full Skein fixture: 514 triples (257 original, 257 dispersed).
///
/// `sizes` rows are canonical single Decision byte lengths; `demands[g]`
/// holds 1-based logical predecessor positions for dispersed triple `g`;
/// `bases[g]` is its acknowledged base. Every demand position must satisfy
/// `1 <= p <= bases[g]`, and `bases[g] == 771 + 3 * g`.
pub(in crate::next) fn analyze(sizes: &[[u64; 3]], demands: &[Vec<u64>], bases: &[u64]) -> Report {
    assert_eq!(sizes.len(), 514, "expected 514 Decision triples");
    assert_eq!(demands.len(), 257, "expected 257 dispersed triples");
    assert_eq!(bases.len(), 257, "expected one base per dispersed triple");
    for (g, base) in bases.iter().enumerate() {
        assert_eq!(
            *base,
            771 + 3 * g as u64,
            "dispersed triple {g} base must be 771 + 3*g"
        );
    }
    measure(257, sizes, demands, bases)
}

/// Internal shape-parameterised oracle used by exhaustive small tests.
fn measure(original: usize, sizes: &[[u64; 3]], demands: &[Vec<u64>], bases: &[u64]) -> Report {
    assert_eq!(
        sizes.len(),
        original + demands.len(),
        "sizes must cover original and dispersed triples"
    );
    assert_eq!(bases.len(), demands.len(), "one base per requesting triple");
    for (g, (base, demand)) in bases.iter().zip(demands).enumerate() {
        let preceding = (DECISIONS_PER_TRIPLE * (original + g)) as u64;
        assert!(
            *base <= preceding,
            "base {base} exceeds preceding {preceding}"
        );
        for &p in demand {
            assert!(p >= 1 && p <= *base, "demand {p} must lie in 1..={base}");
        }
    }

    let new_count = demands.len();
    // One nonempty three-bit demand per distinct source triple and
    // publication. Repeated references cost no additional cold read.
    let mut frequency = vec![[0u64; 8]; sizes.len()];
    let mut sources = Vec::with_capacity(new_count);
    for demand in demands {
        let mut wanted = std::collections::BTreeMap::<usize, usize>::new();
        for &p in demand {
            let i = (p - 1) as usize;
            *wanted.entry(i / 3).or_default() |= 1 << (i % 3);
        }
        for (&triple, &mask) in &wanted {
            frequency[triple][mask] += 1;
        }
        sources.push(wanted.into_keys().collect::<Vec<_>>());
    }
    let mut reads = [0u64; 4];
    let mut calls = [0u64; 4];
    let mut publish = [0u64; 4];
    let mut relaxed = 0u64;
    let mut strict = 0u64;
    let mut relaxed_parts = [0u64; 4];
    for (triple, usages) in frequency.iter().enumerate() {
        let publish_factor = if triple >= original {
            COPIES_AND_CHECKS
        } else {
            0
        };
        let mut relaxed_best = (u64::MAX, 0usize);
        let mut strict_best = (u64::MAX, 0usize);
        for (layout, units) in CUTS.iter().enumerate() {
            let mut written = 0;
            let mut relaxed_reads = 0;
            for &(lo, hi) in *units {
                let bytes = array_bytes(&sizes[triple][lo..hi]);
                let mask = (1usize << hi) - (1usize << lo);
                let hits: u64 = usages
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| i & mask != 0)
                    .map(|(_, count)| count)
                    .sum();
                written += bytes;
                calls[layout] += hits;
                relaxed_reads += hits * bytes;
            }
            let publish_cost = publish_factor * written;
            let strict_reads = usages.iter().sum::<u64>() * written;
            reads[layout] += relaxed_reads;
            publish[layout] += publish_cost;
            let relaxed_cost = relaxed_reads + publish_cost;
            let strict_cost = strict_reads + publish_cost;
            if relaxed_cost < relaxed_best.0 {
                relaxed_best = (relaxed_cost, layout);
            }
            if strict_cost < strict_best.0 {
                strict_best = (strict_cost, layout);
            }
        }
        relaxed += relaxed_best.0;
        strict += strict_best.0;
        relaxed_parts[relaxed_best.1] += 1;
    }

    let pack: Vec<u64> = sizes.iter().map(|lengths| array_bytes(lengths)).collect();

    let mut illegal_cost = vec![u64::MAX / 4; new_count + 1];
    let mut illegal_joins = vec![u64::MAX / 4; new_count + 1];
    let mut legal_cost = vec![u64::MAX / 4; new_count + 1];
    illegal_cost[new_count] = 0;
    illegal_joins[new_count] = 0;
    legal_cost[new_count] = 0;
    let max_window = MAX_WINDOW_DECISIONS / DECISIONS_PER_TRIPLE;

    for start in (0..new_count).rev() {
        for size in 1..=max_window {
            let end = start + size;
            if end > new_count {
                break;
            }
            let cost = window_cost(&sources, &pack, start, end);
            let candidate = cost + illegal_cost[end];
            let joins = (size - 1) as u64 + illegal_joins[end];
            if candidate < illegal_cost[start]
                || (candidate == illegal_cost[start] && joins < illegal_joins[start])
            {
                illegal_cost[start] = candidate;
                illegal_joins[start] = joins;
            }

            let preceding = (DECISIONS_PER_TRIPLE * (original + start)) as u64;
            let crosses_ack = (start + 1..end).any(|g| bases[g] > preceding);
            if !crosses_ack {
                let candidate = cost + legal_cost[end];
                if candidate < legal_cost[start] {
                    legal_cost[start] = candidate;
                }
            }
        }
    }

    Report {
        reads,
        calls,
        publish,
        relaxed,
        strict,
        relaxed_parts,
        legal: legal_cost[0],
        illegal: illegal_cost[0],
        joins: illegal_joins[0],
    }
}

fn array_bytes(lengths: &[u64]) -> u64 {
    lengths.iter().sum::<u64>() + lengths.len() as u64 + 1
}

fn window_cost(sources: &[Vec<usize>], pack: &[u64], start: usize, end: usize) -> u64 {
    let mut seen = BTreeSet::new();
    let mut cost = 0u64;
    for group in sources.iter().take(end).skip(start) {
        for &triple in group {
            if seen.insert(triple) {
                cost += pack[triple];
            }
        }
    }
    cost
}

#[cfg(test)]
mod tests;
