use super::{DAY, WEEK};
use serde_json::{Value, json};

// Fix all N+T names first. In each ordering, forbid the w-1 nearest
// neighbours to either side of a new name. Greedy deletion leaves the
// intermediate names old in every order, even if the hot day changes.
pub fn envelope(old: u128) -> Value {
    let widths = [4, 8, 12, 16, 17, 18, 24, 32, 64, 128, 256];
    let options = widths.map(|w| {
        let n = old + WEEK;
        let limit = (n - WEEK) / (2 * (w - 1) * (WEEK - 1));
        let enough = |orders| n.div_ceil(1 + 2 * (w - 1) * orders) >= WEEK;
        assert!(enough(limit) && !enough(limit + 1));
        json!({"rank_span":w,"simultaneous_orders":limit})
    });
    // An alternative to greedy packing: pick one final global order
    // from a very large prior family. See keyspace.md for the proof.
    let z = DAY / 8;
    let numerator = 3 * WEEK * WEEK;
    let denominator = (old + WEEK) * (DAY - z + 1);
    assert!(4 * numerator < 3 * denominator);
    assert!(2 * 3usize.pow(3) < 4usize.pow(3));
    json!({"spans":options,"moment":z,"bad_ratio_upper_ppm":(numerator*1_000_000).div_ceil(denominator),
        "order_choice_bits":z/3,"max_near_gaps":DAY-1})
}

fn choose(n: u32, k: u32) -> u128 {
    if k > n {
        return 0;
    }
    (0..k).fold(1u128, |v, i| v * u128::from(n - i) / u128::from(i + 1))
}

fn close(fresh: u32) -> u32 {
    let mut bits = fresh;
    let mut n = 0;
    while bits != 0 {
        bits >>= bits.trailing_zeros() + 1;
        n += u32::from(bits & 7 != 0);
    }
    n
}

// An oracle can leave any subset hot. The maximum fresh population
// covered by one output starts at its first new key and spans four
// ranks of the *remaining* population. No directory costs here.
fn outputs(old: u32, mut cold: u32) -> u32 {
    let mut n = 0;
    while cold != 0 {
        let first = cold & cold.wrapping_neg();
        let mut keys = (old | cold) & !(first - 1);
        for _ in 0..4 {
            if keys != 0 {
                let bit = keys & keys.wrapping_neg();
                cold &= !bit;
                keys ^= bit;
            }
        }
        n += 1;
    }
    n
}

pub fn verify() -> Value {
    let mut profiles = 0;
    let mut masks = 0;
    let mut tight = 0;
    let mut moments = 0;
    for (n, t) in [(8, 4), (12, 4), (15, 5), (16, 7)] {
        let full = (1u32 << n) - 1;
        let mut totals = vec![0; t as usize];
        for fresh in (1..=full).filter(|m| m.count_ones() == t) {
            let near = close(fresh);
            for z in 0..t {
                totals[z as usize] += choose(near, z);
            }
            profiles += 1;
            let mut cold = fresh;
            while cold != 0 {
                let out = outputs(full ^ fresh, cold);
                assert!(out + near >= cold.count_ones());
                tight += usize::from(out + near == cold.count_ones());
                masks += 1;
                cold = (cold - 1) & fresh;
            }
        }
        // Count the same factorial moments by forcing z old gaps
        // to 0, 1 or 2. Remaining gaps form a weak composition.
        for z in 0..t {
            let mut count = 0;
            for mut assignment in 0..3u32.pow(z) {
                let mut fixed = 0;
                for _ in 0..z {
                    fixed += assignment % 3;
                    assignment /= 3;
                }
                if fixed <= n - t {
                    count += choose(n - fixed - z, t - z);
                }
            }
            assert_eq!(totals[z as usize], choose(t - 1, z) * count);
            assert!(count <= 3u128.pow(z) * choose(n - z, t - z));
            moments += 1;
        }
    }
    json!({"splits":profiles,"cold_subsets":masks,"tight":tight,"moments":moments})
}
