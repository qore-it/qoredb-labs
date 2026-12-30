//! Each interval sees the same persistent old keys. Ignore every
//! other interval's arrivals when forcing separation in this one.
use super::{DAY, WEEK};
use serde_json::{Value, json};

const WIDTHS: [u128; 3] = [4, 21, 32];
pub const LARGE_MENU: u128 = 648_360_000;

// If selection stops after at most u successes, at least N-(w-1)u
// old keys occurred outside the skipped spans. On the exposed iid
// tape the first L draws must then have at most u successes.
fn exponent(n: u128, a: u128, w: u128, u: u128) -> u128 {
    let l = n.saturating_sub((w - 2) * u);
    let mean = a * l / (n + a);
    if mean <= u {
        return 0;
    }
    (mean - u).pow(2) / (2 * mean)
}

fn guaranteed(n: u128, a: u128, w: u128, bits: u128) -> u128 {
    // Condition independently on the two scopes' exact arrival counts
    // at a fixed mix per frame. Pay for all subdivisions and menus.
    assert_eq!(n % 1801, 0);
    assert_eq!(a % 1801, 0);
    let events = (n + WEEK + 1).pow(2) * 28 * WIDTHS.len() as u128 * 2;
    let required = bits + u128::from(events.ilog2() + 1);
    let enough = |x| exponent(n, a, w, x) >= required;
    let (mut lo, mut hi) = (0, a);
    assert!(enough(lo) && !enough(hi));
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if enough(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    assert!(enough(lo) && !enough(lo + 1));
    lo + 1
}

pub struct Bound {
    pub width: u128,
    pub pages: u128,
    pub small_menu: u128,
    pub fixed: u128,
    pub report: Value,
}

pub fn bound(n: u128, width: u128) -> Bound {
    assert!(WIDTHS.contains(&width));
    // For just one fixed permutation, alternate one new key and
    // w-1 persistent separators, throughout the week.
    assert!(n >= (WEEK - 1) * (width - 1));
    let mut menus = vec![];
    let mut pages = 0;
    let mut small_menu = 0;
    for bits in [256, LARGE_MENU] {
        let mut rows = vec![];
        let mut best = (0, 0);
        for m in 1..=7 {
            assert_eq!(WEEK % m, 0);
            let a = WEEK / m;
            let y = guaranteed(n, a, width, bits);
            let forced = m * y.saturating_sub(DAY);
            best = best.max((forced, m));
            rows.push(json!({"intervals":m,"fresh_per_interval":a,"separated":y,
                "forced_outputs":forced,"last_exponent":exponent(n,a,width,y-1),
                "next_exponent":exponent(n,a,width,y)}));
        }
        assert!(best.0 > 0 && best.0 <= WEEK - DAY);
        menus.push(json!({"bits":bits,"best_intervals":best.1,
            "pages":best.0,"rows":rows}));
        if bits == LARGE_MENU {
            pages = best.0;
        } else {
            small_menu = best.0;
        }
    }
    Bound {
        width,
        pages,
        small_menu,
        fixed: WEEK - DAY,
        report: json!({"rank_span":width,"fixed_order":WEEK-DAY,"menus":menus}),
    }
}

fn greedy(fresh: u32, n: u32, w: u32) -> u32 {
    let mut skip = 0u32;
    let mut selected = 0;
    for i in 0..n {
        let key = 1 << i;
        if fresh & key == 0 {
            skip = skip.saturating_sub(1);
        } else if skip == 0 {
            selected |= key;
            skip = w - 1;
        }
    }
    selected
}

fn subsets(mask: u32) -> impl Iterator<Item = u32> {
    std::iter::successors(Some(mask), move |&m| m.checked_sub(1).map(|v| v & mask))
}

fn separated(mut set: u32, old: u32, w: u32) -> bool {
    while set != 0 {
        let first = set & set.wrapping_neg();
        set ^= first;
        if set != 0 {
            let next = set & set.wrapping_neg();
            if (old & (next - first)).count_ones() < w - 1 {
                return false;
            }
        }
    }
    true
}

// Exact minimum number of contiguous windows of w cold ranks needed
// to cover the inserted keys. A window may include any old ranks.
fn cover(mut cold: u32, old: u32, w: u32) -> u32 {
    let mut pages = 0;
    while cold != 0 {
        let first = cold & cold.wrapping_neg();
        let mut rest = (old | cold) & !(first - 1);
        for _ in 0..w {
            if rest == 0 {
                break;
            }
            let bit = rest & rest.wrapping_neg();
            rest ^= bit;
            cold &= !bit;
        }
        pages += 1;
    }
    pages
}

// Check the iid tape implication for every small word, including
// the worst possible suffix if the unblocked tape ended before L.
fn check_tape(fresh: u32, n: u32, w: u32, y: u32) -> usize {
    let mut ones = 0;
    let mut used = 0;
    let mut blocked = 0u32;
    let a = fresh.count_ones();
    let mut checks = 0;
    for u in y..=a {
        let Some(l) = (n - a).checked_sub((w - 2) * u) else {
            continue;
        };
        for i in 0..n {
            let success = fresh & (1 << i) != 0;
            if blocked == 0 {
                if used < l {
                    ones += u32::from(success);
                }
                used += 1;
                if success {
                    blocked = w - 1;
                }
            } else if !success {
                blocked -= 1;
            }
        }
        assert!(ones + l.saturating_sub(used) <= u);
        checks += 1;
        (ones, used, blocked) = (0, 0, 0);
    }
    checks
}

pub fn finite() -> Value {
    let mut words = 0;
    let mut buffers = 0;
    let mut tapes = 0;
    let mut tight = 0;
    for (n, w) in [(8, 2), (10, 3), (11, 4), (12, 6), (12, 9)] {
        let full = (1 << n) - 1;
        for fresh in 1..full {
            let old = full ^ fresh;
            let chosen = greedy(fresh, n, w);
            let y = chosen.count_ones();
            assert!(separated(chosen, old, w));
            let mut largest = 0;
            for cold in subsets(fresh) {
                if separated(cold, old, w) {
                    largest = largest.max(cold.count_ones());
                }
                let actual = cover(cold, old, w);
                let hot = (fresh ^ cold).count_ones();
                assert!(actual >= (cold & chosen).count_ones());
                assert!(actual + hot >= y);
                tight += usize::from(actual + hot == y);
                buffers += 1;
            }
            assert_eq!(y, largest);
            tapes += check_tape(fresh, n, w, y);
            words += 1;
        }
    }
    json!({"words":words,"buffer_choices":buffers,"tight":tight,"tape_checks":tapes})
}
