//! Upper bound the weighted count of all page labelings. No floating
//! point, including when taking the difference of adjacent powers.
use super::logs::{SCALE, ln};

const Q: u128 = 1 << 40;

pub fn page_terms(m: u128, l: u32) -> impl Iterator<Item = (u128, u128)> {
    let newest = 1u128 << l;
    let mut sum = 0;
    (0..m).map(move |age| {
        sum += newest >> age.min(u128::from(l));
        (sum, sum - newest)
    })
}

// Enclose (a/b)^k in units of 1/Q.
fn power(a: u128, b: u128, k: u32) -> (u128, u128) {
    let (mut lo, mut hi) = (Q, Q);
    for _ in 0..k {
        lo = lo * a / b;
        hi = (hi * a).div_ceil(b);
    }
    (lo, hi)
}

pub fn log_page(m: u128, b: u32, l: u32) -> i128 {
    let max = page_terms(m, l).last().unwrap().0;
    let mut hi = 0;
    for (all, except) in page_terms(m, l) {
        hi += power(all, max, b).1 - power(except, max, b).0;
    }
    // Integer S_y terms are distinct. Extending the sum to every
    // integer up to max leaves at most 2^l terms after cancellation.
    hi = hi.min((1u128 << l).min(m) * Q);
    i128::from(b) * ln(max).1 + ln(hi).1 - ln(Q).0
}

fn factorial(n: u128) -> (i128, i128) {
    let (lo, hi) = ln(n);
    let loss = (n as i128 - 1) * SCALE as i128;
    (n as i128 * lo - loss, n as i128 * hi - loss + (hi + 1) / 2)
}

fn bits_upper(value: i128) -> i128 {
    let (lo, hi) = ln(2);
    value.div_euclid(if value >= 0 { lo } else { hi })
}

pub struct Calendar {
    pub n: u128,
    pub days: u128,
    pub daily: u128,
    pub occupancy_bits: u128,
    discounts: Vec<(u128, i128)>,
}
impl Calendar {
    pub fn new(days: u128, daily: u128, b: u32) -> Self {
        let n = days * daily;
        let pages = n / u128::from(b);
        assert_eq!(pages * u128::from(b), n);
        let (lo, hi) = factorial(n);
        let assignments = lo - days as i128 * factorial(daily).1;
        let log_b_fact = (1..=b).map(|i| ln(u128::from(i)).0).sum::<i128>();
        let probability = hi - pages as i128 * log_b_fact - n as i128 * ln(pages).0;
        // Draws from a 128-bit scope are distinct with probability
        // greater than one half. Return one bit for conditioning.
        assert!(n < 1u128 << 64);
        let occupancy_bits = (-bits_upper(probability) - 1).max(0) as u128;
        let discounts = (1..=20)
            .map(|l| {
                let moment = pages as i128 * log_page(days, b, l);
                (u128::from(l), bits_upper(moment - assignments))
            })
            .collect();
        Self {
            n,
            days,
            daily,
            occupancy_bits,
            discounts,
        }
    }

    // Advice + shared waiting credits + log2(Z^pages / assignments)
    // must pay for L times the number of never-rewritten names.
    pub fn floor(&self, advice: u128, front: u128, static_cost: bool) -> Option<(u128, u128)> {
        let reserved = if static_cost { self.occupancy_bits } else { 0 };
        let budget = advice.checked_sub(reserved)? + front * (self.days - 1);
        let mut best = (0, 0);
        for &(l, extra) in &self.discounts {
            let covered = u128::try_from(budget as i128 + extra).unwrap() / l;
            let repeats = self.n.saturating_sub(covered);
            if repeats > best.0 {
                best = (repeats, l);
            }
        }
        Some(best)
    }

    pub fn min_advice(&self, front: u128) -> u128 {
        self.discounts
            .iter()
            .map(|&(l, extra)| {
                let want = (self.n * l) as i128 - extra - (front * (self.days - 1)) as i128;
                want.max(0) as u128
            })
            .max()
            .unwrap()
    }

    // For ANY j occupied entries, Z_j <= min(m,2^l) S_max^j.
    // The product over nonempty pages depends only on their count,
    // so this also covers advice which chooses their loads.
    pub fn slack(&self, pages: u128, front: u128, advice: u128) -> (u128, u128) {
        let n = self.n as i128;
        let assignments = factorial(self.n).0 - self.days as i128 * factorial(self.daily).1;
        let (mut min_bits, mut repeats) = (0, 0);
        for l in 1u32..=20 {
            let s = 1u128 << l;
            let weighted = self.days.saturating_sub(u128::from(l)) + 2 * s
                - ((2 * s) >> self.days.min(u128::from(l)));
            assert_eq!(weighted, page_terms(self.days, l).last().unwrap().0);
            let total = pages as i128 * ln(s.min(self.days)).1 + n * ln(weighted).1;
            let bound = n * i128::from(l)
                - bits_upper(total - assignments)
                - (front * (self.days - 1)) as i128;
            let needed = bound.max(0) as u128;
            min_bits = min_bits.max(needed);
            repeats = repeats.max(needed.saturating_sub(advice).div_ceil(u128::from(l)));
        }
        (min_bits, repeats)
    }
}

#[test]
fn directed_bounds_include_small_exact_moments() {
    for m in 1u128..=7 {
        for b in 1..=4 {
            for l in 1u32..=6 {
                let mut exact = 0;
                for mut code in 0..m.pow(b) {
                    let mut ages = vec![];
                    for _ in 0..b {
                        ages.push(code % m);
                        code /= m;
                    }
                    let newest = *ages.iter().max().unwrap();
                    let weight = ages
                        .iter()
                        .map(|a| l.saturating_sub((newest - a) as u32))
                        .sum::<u32>();
                    exact += 1u128 << weight;
                }
                let counted = page_terms(m, l)
                    .map(|(a, c)| a.pow(b) - c.pow(b))
                    .sum::<u128>();
                assert_eq!(exact, counted);
                let bound = log_page(m, b, l);
                assert!(ln(exact).0 <= bound && bound - ln(exact).0 < 100_000_000);
            }
        }
    }
}
