//! Count assignments, not combinations of successful individual reads.
use super::*;

fn choose(n: u64, k: u64) -> u64 {
    if k > n {
        return 0;
    }
    (1..=k).fold(1, |v, i| v * (n + 1 - i) / i)
}

fn losses(slots: u64, k: u64, missing: u64) -> [u64; 2] {
    let total = choose(slots, k + 2);
    let failed = (3..=k + 2)
        .map(|hits| choose(missing, hits) * choose(slots - missing, k + 2 - hits))
        .sum();
    [failed, total]
}

pub(super) fn check() -> Result<Value> {
    let mut rows = vec![];
    for slots in [4u64, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128] {
        for k in 1..=4 {
            if slots < k + 2 {
                continue;
            }
            let [independent, total] = losses(slots, k, 2);
            require(
                independent == 0 && total > 0,
                "two isolated losses exhausted placement",
            )?;
            let mut worst = 0;
            let mut affected = 0;
            for a in 0..4 {
                for b in a + 1..4 {
                    let down = (0..slots).filter(|s| s % 4 == a || s % 4 == b).count() as u64;
                    let [failed, _] = losses(slots, k, down);
                    affected += usize::from(failed > 0);
                    worst = worst.max(failed);
                }
            }
            rows.push(
                json!({"sites":slots,"k":k,"supports":total,"unavailable_independent":independent,
                "grouped_loss_pairs_with_gaps":affected,"worst_grouped_unavailable":worst,
                "worst_grouped_unavailable_ppm":(worst*1_000_000).div_ceil(total)}),
            );
        }
    }
    Ok(
        json!({"assignment":"all distinct k+2 supports with balanced role permutations",
        "sensitivity":"same slots mapped cyclically to four physical sites; remove each pair of sites",
        "rows":rows}),
    )
}

#[test]
fn grouping_endpoints_can_remove_every_copy_of_a_root() {
    assert_eq!(losses(8, 1, 2), [0, 56]);
    assert_eq!(losses(8, 1, 4), [4, 56]);
    assert_eq!(losses(8, 2, 4), [17, 70]);
    assert_eq!(losses(8, 4, 4), [22, 28]);
}
