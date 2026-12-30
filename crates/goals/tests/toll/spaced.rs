//! Enumerate all single-owner service cuts on short fixed traces.
//! Check the time and cache inequalities using integers, not logs.
use serde_json::{Value, json};

// Ticks are 1/(x*p) apart. For a fixed group partition and fixed
// cache use the combined charge is affine in each completion delay.
// Enumerate both extremes; minimize independently over old reads.
fn consecutive() -> u64 {
    let mut tests = 0;
    for p in 1i64..=10 {
        for n in 1..=p {
            // Each arrival waits, closes now or closes just before
            // the next one. Include every possible pending suffix.
            for mut code in 0..3i64.pow(n as u32) {
                let (mut start, mut last, mut charge) = (0, None, 0);
                for t in 0..n {
                    let option = code % 3;
                    code /= 3;
                    if option == 0 {
                        continue;
                    }
                    let end = t + option - 1;
                    let k = t - start + 1;
                    let wait: i64 = (start..=t).map(|arrival| end - arrival).sum();
                    let length = end - last.unwrap_or(0);
                    let min_charge = (0..=p)
                        .map(|r| {
                            let cached = p - r;
                            // At most Z sectors resident at time zero.
                            let initial = if last.is_none() { cached } else { 0 };
                            2 * p * (4 + r - 5 * k + initial) + 25 * wait + 14 * cached * length
                        })
                        .min()
                        .unwrap();
                    charge += min_charge;
                    assert!(charge >= 0, "{p}/{n} at {t}");
                    start = t + 1;
                    last = Some(end);
                }
                tests += 1;
            }
        }
    }
    tests
}

pub fn verify() -> Value {
    let (mut schedules, mut epochs, mut loaded) = (0u64, 0u64, 0u64);
    // In units of P/T the spacing for p pages is 1/p. Measure
    // time here in ticks T*p/P, so consecutive arrivals differ by 1.
    for p in 1..=12u128 {
        for n in 1..=10 {
            for mask in 0u32..1 << n {
                let mut pending = 0u128;
                for j in 0..n {
                    pending += 1;
                    if mask & (1 << j) == 0 {
                        continue;
                    }
                    let k = pending;
                    let waiting: u128 = (0..k).sum();
                    let length = k - 1;
                    for cached in 0..=p {
                        let actual = 4 + p - cached;
                        // Multiply by p: all waiting and cache
                        // intervals use the same artificial clock.
                        assert!(actual * p + 8 * waiting + 4 * cached * length >= 4 * k * p);
                        loaded += 1;
                    }
                    epochs += 1;
                    pending = 0;
                }
                schedules += 1;
            }
        }
    }
    // Change just the proof primitive: give one six-page scan reusable
    // certification, no further reads. One region, H=1, T=7, Z=0.
    let mut pending = 0;
    let mut shared = 6;
    for _ in 0..7 {
        pending += 1;
        if pending > 1 {
            shared += 4;
            pending = 0;
        }
    }
    assert_eq!((pending, shared), (1, 18));
    assert!(shared < 5 * (7 - pending));
    json!({"schedules":schedules,"epochs":epochs,"cache_cases":loaded,
        "consecutive_cache_checks":consecutive(),
        "reusable_proof":{"charged_once":shared,"wrongly_transferred_floor":5*(7-pending)}})
}
