//! Count run-label assignments even when the directory already knows
//! every member name. No entropy assumption about the name bytes.
use super::logs::{SCALE, ln};
use serde_json::{Value, json};

pub const PER_DAY: u64 = 15_560_640_000;
pub const RAM: u64 = 2_048_000_000_000;

fn factorial(n: u64) -> (i128, i128) {
    if n < 2 {
        return (0, 0);
    }
    let (lo, hi) = ln(n.into());
    let loss = (i128::from(n) - 1) * SCALE as i128;
    // Integral below the right sum, trapezoids below the integral.
    (
        i128::from(n) * lo - loss,
        i128::from(n) * hi + (hi + 1) / 2 - loss,
    )
}

// A prefix with `count` equal completed runs and, optionally, a
// different-sized base or remainder. All sizes here are public.
#[derive(Clone, Copy)]
pub struct Shape {
    pub count: u64,
    pub other: u64,
}

impl Shape {
    pub fn daily(n: u64) -> Self {
        Self {
            count: n / PER_DAY,
            other: n % PER_DAY,
        }
    }
    pub fn total(self) -> u64 {
        self.count * PER_DAY + self.other
    }
    pub fn runs(self) -> u64 {
        self.count + u64::from(self.other != 0)
    }
    fn assignment_log(self) -> i128 {
        factorial(self.total()).0
            - i128::from(self.count) * factorial(PER_DAY).1
            - factorial(self.other).1
    }

    // This second bound pays for all name-dependent advice. A high
    // probe count on only a few names need not produce a bad batch.
    pub fn fresh_bits(self, k: u64, offers: u64) -> u64 {
        let (n, m) = (self.total(), self.runs());
        assert!(k > 0 && k < m && self.other > 0);
        let rare = u128::from(n + offers) * u128::from(m);
        assert!(u128::from(n) * rare < 1u128 << 127);
        assert!(u128::from(n) * u128::from(n - 1) / 2 < 1u128 << 127);
        // For independent draws, product p_i^n_i is at most
        // product ((k+delta)*n_i/n)^n_i by weighted AM-GM.
        // One bit each covers rare long lists and conditioning on
        // no duplicate names. Using k rather than k+delta costs <1 bit.
        let cost = i128::from(n) * (ln(n.into()).0 - ln(k.into()).1)
            - i128::from(n - self.other) * ln(PER_DAY.into()).1
            - i128::from(self.other) * ln(self.other.into()).1;
        u64::try_from(cost.max(0) / ln(2).1)
            .unwrap()
            .saturating_sub(2)
    }

    pub fn floor(self, k: u64, exceptions: u64) -> u64 {
        let (m, n) = (self.runs(), self.total());
        assert!(k > 0 && exceptions <= n);
        if k >= m || u128::from(exceptions) * u128::from(m) >= u128::from(n) * u128::from(m - k) {
            return 0;
        }
        let mut covered = volume(n, m, k, exceptions);
        let rest = n - self.other;
        if exceptions == 0 && k > 1 && self.other * (k - 1) > rest {
            // Weight a large base B by w=B(k-1)/(n-B) and each
            // other label by 1. The weighted product of allowed sets
            // is at most (w+k-1)^n; each legal assignment weighs w^B.
            let high = |x: u64| ln(x.into()).1;
            let low = |x: u64| ln(x.into()).0;
            let cap = i128::from(n) * high(n) - i128::from(self.other) * low(self.other)
                + i128::from(rest) * (high(k - 1) - low(rest));
            covered = covered.min(cap);
        }
        let need = (self.assignment_log() - covered).max(0);
        u64::try_from(need / ln(2).1).unwrap()
    }

    pub fn min_candidates(self, copies: u64) -> u64 {
        let fits = |k| self.floor(k, 0) * copies <= 8 * RAM;
        let (mut lo, mut hi) = (1, self.runs());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if fits(mid) {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        assert!(fits(lo) && (lo == 1 || !fits(lo - 1)));
        lo
    }

    pub fn min_moved(self, k: u64, copies: u64) -> u64 {
        let n = self.total();
        let fits = |ppm: u64| {
            let moved = (u128::from(n) * u128::from(ppm) / 1_000_000) as u64;
            self.floor(k, moved) * copies <= 8 * RAM
        };
        let (mut lo, mut hi) = (0, 1_000_000);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if fits(mid) {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        assert!(fits(lo) && (lo == 0 || !fits(lo - 1)));
        lo
    }
}

#[test]
fn two_choices_do_not_make_an_unbalanced_assignment_free() {
    let delta = Shape { count: 7, other: 0 };
    let layered = Shape {
        count: 7,
        other: 223 * PER_DAY,
    };
    // Even if every list can afford the base, naming the right one
    // of seven recent runs still distinguishes the recent assignments.
    assert!(layered.floor(2, 0) > 7 * PER_DAY * 2);
    assert!(layered.floor(2, 0).abs_diff(delta.floor(1, 0)) < 100);
    assert_eq!(layered.floor(8, 0), 0);
}

// Bound the first e+1 coefficients of (k+(m-k)z)^n at
// z = e*k/((n-e)*(m-k)) <= 1. Every exception set is included.
fn volume(n: u64, m: u64, k: u64, e: u64) -> i128 {
    if e == 0 {
        return i128::from(n) * ln(k.into()).1;
    }
    let high = |x: u64| ln(x.into()).1;
    let low = |x: u64| ln(x.into()).0;
    i128::from(n) * high(n)
        + i128::from(n - e) * (high(k) - low(n - e))
        + i128::from(e) * (high(m - k) - low(e))
}

// For finite counts compare the power-series bound with assignments
// accepted by ALL candidate lists, considering key permutations alike.
fn multiplicities(masks: &[u8], counts: &mut [u8; 4]) -> u64 {
    let Some((&first, rest)) = masks.split_first() else {
        return 1;
    };
    let mut sum = 0;
    for j in 0..4 {
        if first & (1 << j) != 0 && counts[j] < 2 {
            counts[j] += 1;
            sum += multiplicities(rest, counts);
            counts[j] -= 1;
        }
    }
    sum
}

fn visit(options: &[u8], depth: usize, lst: &mut [u8; 8], results: &mut Vec<u64>) {
    if depth == lst.len() {
        results.push(multiplicities(lst, &mut [0; 4]));
        return;
    }
    for (i, &mask) in options.iter().enumerate() {
        lst[depth] = mask;
        visit(&options[i..], depth + 1, lst, results);
    }
}

pub fn finite() -> Vec<Value> {
    let all = multiplicities(&[15; 8], &mut [0; 4]);
    assert_eq!(all, 2520);
    let mut out = vec![];
    for (k, expected) in [(1u32, 1), (2, 36), (4, 2520)] {
        let options: Vec<_> = (1u8..=15).filter(|m| m.count_ones() == k).collect();
        let mut results = vec![];
        visit(&options, 0, &mut [0; 8], &mut results);
        let max = *results.iter().max().unwrap();
        assert_eq!(max, expected);
        assert!(max <= u64::from(k).pow(8));
        out.push(
            json!({"k":k,"assignment_count":all,"list_multisets":results.len(),
            "most_assignments_covered":max,"necessary_advice_strings":all.div_ceil(max)}),
        );
    }
    out
}

#[test]
fn moved_labels_are_exceptions_not_free_information() {
    for n in 1..=18u64 {
        let actual: u128 = (1..=n).map(u128::from).product();
        let (lo, hi) = factorial(n);
        let (exact_lo, exact_hi) = ln(actual);
        assert!(lo <= exact_hi && hi >= exact_lo);
        for m in 2..=7u64 {
            for k in 1..m {
                let mut sum = 0u128;
                let mut choose = 1;
                for e in 0..=n {
                    if e * m >= n * (m - k) {
                        break;
                    }
                    sum += choose
                        * u128::from(k).pow((n - e) as u32)
                        * u128::from(m - k).pow(e as u32);
                    assert!(volume(n, m, k, e) >= ln(sum).0);
                    choose = choose * u128::from(n - e) / u128::from(e + 1);
                }
            }
        }
    }
}
