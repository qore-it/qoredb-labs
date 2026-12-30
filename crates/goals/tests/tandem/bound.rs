use super::{
    logs::{SCALE, ln},
    single,
};
use serde_json::{Value, json};

const RAM: u128 = 2_048_000_000_000;
const GRID: usize = 128;

#[derive(Clone, Copy)]
struct Interval {
    low: i128,
    high: i128,
}

impl Interval {
    fn ln(n: u128) -> Self {
        let (low, high) = ln(n);
        Self { low, high }
    }

    fn times(self, n: u128) -> Self {
        Self {
            low: self.low * n as i128,
            high: self.high * n as i128,
        }
    }

    fn less(self, other: Self) -> Self {
        Self {
            low: self.low - other.high,
            high: self.high - other.low,
        }
    }

    fn plus(self, other: Self) -> Self {
        Self {
            low: self.low + other.low,
            high: self.high + other.high,
        }
    }

    fn cheaper(self, other: Self) -> Self {
        Self {
            low: self.low.min(other.low),
            high: self.high.min(other.high),
        }
    }

    fn divide(self, d: u128) -> Self {
        assert!(self.low >= 0);
        Self {
            low: self.low / d as i128,
            high: (self.high + d as i128 - 1) / d as i128,
        }
    }
}

pub struct Factorials(Vec<Interval>);

#[derive(Clone, Copy)]
struct Shape {
    b: u128,
    forward: u128,
    reverse: u128,
    prefix: u32,
}

#[derive(Clone, Copy)]
struct Cost {
    n: u128,
    groups: u128,
    prefix: u32,
    lower: u128,
    upper: u128,
}

impl Cost {
    fn hints(self) -> u128 {
        u128::from(64 - self.prefix - (self.n - 1).ilog2() - 1)
    }
    fn net(self, hints: u128) -> u128 {
        self.lower.saturating_sub(hints * self.n * self.groups)
    }
    fn bytes(self) -> u128 {
        self.lower.div_ceil(8)
    }
    fn summary(self) -> Value {
        let members = self.n * self.groups;
        json!({"n":self.n,"groups":self.groups,"charged_names":members,
            "floor_bytes":self.bytes(),"bound_high_bytes":self.upper.div_ceil(8),
            "spare_handle_bits":self.hints(),"after_spare_bytes":self.net(self.hints()).div_ceil(8),
            "uniform_hint_bits_needed":self.lower.saturating_sub(RAM*8).div_ceil(members)})
    }
}

impl Factorials {
    pub fn new() -> Self {
        let mut rows = vec![Interval { low: 0, high: 0 }];
        for n in 1..=8192 {
            rows.push(rows.last().unwrap().plus(Interval::ln(n)));
        }
        Self(rows)
    }

    fn fact(&self, n: u128) -> Interval {
        if let Some(&cost) = self.0.get(n as usize) {
            return cost;
        }
        // Integral of ln(x) on [1,n], plus at most ln(n).
        let log = Interval::ln(n);
        let area = (n as i128 - 1) * SCALE as i128;
        Interval {
            low: log.low * n as i128 - area,
            high: log.high * (n + 1) as i128 - area,
        }
    }

    fn group(&self, n: u128, s: Shape) -> Interval {
        let cover = |f: u128, r: u128| {
            let width = n.min(f * s.b);
            // Fix the actual sector for every reverse handle. No
            // valid selection maps more than b handles to one page.
            let permutations = self.fact(width).times(n).divide(width);
            permutations.plus(Interval::ln(r).times(n))
        };
        let maximum = if s.forward == 1 && s.reverse == 1 {
            self.fact(s.b).times(n / s.b).plus(self.fact(n % s.b))
        } else {
            cover(s.forward, s.reverse).cheaper(cover(s.reverse, s.forward))
        };
        self.fact(n).less(maximum)
    }

    fn cost(&self, n: u128, s: Shape, total: u128) -> Cost {
        assert!((2..=1 << (64 - s.prefix)).contains(&n));
        let groups = total / n;
        assert!(total.div_ceil(n) <= 1 << s.prefix);
        assert!(total - groups * n < n);
        let bound = self.group(n, s).times(groups);
        let (lo, hi) = ln(2);
        let lower = (bound.low.max(0) as u128).div_ceil(hi as u128);
        let upper = (bound.high.max(0) as u128).div_ceil(lo as u128);
        // Capacity is an integer number of bits. Refute the preceding
        // integer directly in log units before rounding to bytes.
        if lower > 0 {
            assert!((lower - 1) * (hi as u128) < bound.low as u128);
        }
        assert!(lower <= upper);
        Cost {
            n,
            groups,
            prefix: s.prefix,
            lower,
            upper,
        }
    }

    pub fn controls(&self) -> usize {
        let mut cases = 0;
        for b in [1, 2, 3, 6, 21, 28] {
            for n in 2..=100 {
                let s = Shape {
                    b,
                    forward: 1,
                    reverse: 1,
                    prefix: 37,
                };
                let exact = single::bits_per_key(n as u64, b as u64) as u128;
                let c = self.cost(n, s, n);
                let odd_factor = (3..=n)
                    .step_by(2)
                    .filter(|p| (2..*p).all(|v| p % v != 0))
                    .any(|p| {
                        let exponent = |k: u128| (1..=5).map(|j| k / p.pow(j)).sum::<u128>();
                        exponent(n) > n / b * exponent(b) + exponent(n % b)
                    });
                assert_eq!(c.lower, exact + u128::from(odd_factor));
                cases += 1;
            }
        }
        cases
    }

    fn thresholds(&self, total: u128, s: Shape) -> Value {
        // Use whole blocks of 2b; at r=1 the counting bound is
        // attainable for both forward widths with a free member set.
        // Prepend the trivial one-page control only when that many
        // initial owners can actually be addressed.
        let grid = (total.div_ceil(s.b) <= 1 << s.prefix)
            .then(|| self.cost(s.b, s, total))
            .into_iter()
            .chain((1..=GRID as u128).map(|k| self.cost(2 * s.b * k, s, total)))
            .collect::<Vec<_>>();
        let threshold = |copies: u128| {
            let budget = 8 * RAM / copies;
            let first = grid.iter().position(|c| c.lower > budget).unwrap();
            assert!(first > 0);
            let before = grid[first - 1];
            assert!(grid[..first].iter().all(|c| c.upper <= budget));
            json!({"copies":copies,"previous":before.summary(),"first_excluded":grid[first].summary()})
        };
        let rank = 64 - s.prefix;
        let powers = (6..=rank)
            .map(|k| self.cost(1 << k, s, total))
            .collect::<Vec<_>>();
        let index = powers
            .iter()
            .position(|c| c.net(c.hints()) > 8 * RAM)
            .unwrap();
        assert!(index > 0);
        assert!(
            powers[..index]
                .iter()
                .all(|c| c.upper <= 8 * RAM + c.hints() * c.n * c.groups)
        );
        let sample = [10, 12, 16, 20, rank as usize].map(|k| powers[k - 6].summary());
        json!({"capacity":s.b,"f":s.forward,"r":s.reverse,
            "copy_limits":[threshold(1),threshold(4)],
            "spare_previous":powers[index-1].summary(),"spare_first":powers[index].summary(),
            "concentrations":sample})
    }

    pub fn report(&self, pb: u128) -> Value {
        let total = 1801 * (pb * 1_000_000_000 - 8_640_000);
        let prefix = if pb == 2 { 37 } else { 40 };
        let mut rows = vec![];
        for b in [21, 28] {
            for (forward, reverse) in [(1, 1), (1, 2), (2, 1), (2, 2)] {
                let s = Shape {
                    b,
                    forward,
                    reverse,
                    prefix,
                };
                let swap = Shape {
                    forward: reverse,
                    reverse: forward,
                    ..s
                };
                for k in [1, 4, 16, 128] {
                    let n = 2 * b * k;
                    assert_eq!(
                        self.cost(n, s, total).lower,
                        self.cost(n, swap, total).lower
                    );
                }
                rows.push(self.thresholds(total, s));
            }
        }
        json!({"pb":pb,"old_names":total,"prefix_bits":prefix,"rank_bits":64-prefix,
            "budget_bytes":RAM,"whole_block_grid":GRID,"variants":rows})
    }
}
