//! Calendar decisions use integer enclosures of log-factorials.
use super::logs::{SCALE, ln};
use serde_json::{Value, json};

pub const DAY: u128 = 15_560_640_000;
pub const RAM: u128 = 2_048_000_000_000;

#[derive(Clone, Copy)]
struct Range {
    lo: i128,
    hi: i128,
}

fn small(n: u128) -> Range {
    let (mut lo, mut hi) = (0, 0);
    for i in 2..=n {
        let (a, b) = ln(i);
        lo += a;
        hi += b;
    }
    Range { lo, hi }
}

fn main_term(n: u128) -> Range {
    let (a, b) = ln(n);
    let n = n as i128;
    Range {
        lo: (2 * n + 1) * a / 2 - n * SCALE as i128,
        hi: ((2 * n + 1) * b + 1) / 2 - n * SCALE as i128,
    }
}

fn factorial(n: u128) -> Range {
    const START: u128 = 128;
    if n <= START {
        return small(n);
    }
    // c(n) = ln(n!) - (n+1/2)ln(n) + n. Its step lies in
    // [-1/(12n(n+1)),0], by the odd series for ln(1+1/n).
    let start = small(START);
    let a = main_term(START);
    let b = main_term(n);
    Range {
        lo: b.lo + start.lo - a.hi - SCALE.div_ceil(12 * START) as i128,
        hi: b.hi + start.hi - a.lo,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Tile {
    pub bytes: u8,
    pub slots: u128,
    pub size: u128,
    pub pages: u128,
}
impl Tile {
    pub fn new(bytes: u8) -> Self {
        assert!(bytes <= 5);
        let slots = 512 / (16 + u128::from(bytes));
        let size = if bytes == 0 {
            slots
        } else {
            ((1u128 << (8 * bytes)) / slots * slots).min(DAY)
        };
        let pages = DAY / size * size.div_ceil(slots) + (DAY % size).div_ceil(slots);
        assert_eq!(pages, DAY.div_ceil(slots));
        Self {
            bytes,
            slots,
            size,
            pages,
        }
    }
}

#[derive(Debug)]
pub struct Certificate {
    pub lower: u128,
    pub upper: u128,
    pub daily_rise: u128,
    pub batches: Vec<usize>,
    pub peak_day: usize,
    pub open_days: usize,
    pub fixed_width_days: usize,
    pub fixed_lower: u128,
    pub fixed_bits: u128,
    pub daily_bits: u128,
    pub last_close_bits: u128,
}

impl Certificate {
    // A different calendar can be chosen for each history. Even
    // counting every subset of daily boundaries costs at most m bits.
    pub fn adaptive_floor(&self) -> u128 {
        self.lower
            .saturating_sub(self.batches.iter().sum::<usize>() as u128)
    }

    // A new target code and the preceding code must coexist if
    // publication uses two complete, independently allocated buffers.
    pub fn double_buffer_floor(&self) -> u128 {
        (7 * (2 * self.lower).saturating_sub(self.daily_rise)).div_ceil(40)
    }

    pub fn report(&self) -> Value {
        json!({"lower_bits":self.lower,"upper_bits":self.upper,
            "daily_rise_upper_bits":self.daily_rise,
            "all_calendars_dual_prefix_cell_bytes":self.double_buffer_floor(),
            "adaptive_bytes":self.adaptive_floor().div_ceil(8),
            "closing_lengths":self.batches,"binding_day":self.peak_day,
            "unsettled_at_peak":self.open_days,"best_regular_days":self.fixed_width_days,
            "regular_bits_lower":self.fixed_lower,"regular_bits_upper":self.fixed_bits,"daily_bits_upper":self.daily_bits,
            "all_at_end_bits_upper":self.last_close_bits})
    }
}

pub struct Calendar {
    totals: Vec<Range>,
    tile_sum: Range,
    unit: Range,
}

impl Calendar {
    pub fn new(days: usize, tile: Tile) -> Self {
        let count = (DAY / tile.size) as i128;
        let full = factorial(tile.size);
        let last = factorial(DAY % tile.size);
        let (lo, hi) = ln(2);
        Self {
            totals: (0..=days).map(|d| factorial(d as u128 * DAY)).collect(),
            tile_sum: Range {
                lo: count * full.lo + last.lo,
                hi: count * full.hi + last.hi,
            },
            unit: Range { lo, hi },
        }
    }

    // A prefix of u days has already settled. The next batch
    // closes at v. Open-cut cost increases up to day v-1.
    fn edge(&self, u: usize, v: usize, upper: bool) -> (i128, i128, i128) {
        let n = |t: usize| {
            if upper {
                self.totals[t].hi
            } else {
                self.totals[t].lo
            }
        };
        let whole = if upper {
            self.totals[v - u].lo
        } else {
            self.totals[v - u].hi
        };
        let temporary = if upper {
            self.tile_sum.lo
        } else {
            self.tile_sum.hi
        };
        let prior = n(v - 1) - (v - u - 1) as i128 * temporary;
        let closing = n(v) - whole;
        (prior, closing, whole)
    }

    fn bits(&self, score: i128, upper: bool) -> u128 {
        let unit = if upper { self.unit.lo } else { self.unit.hi };
        (score.max(0) as u128).div_ceil(unit as u128)
    }

    // Keep the greatest sum of settled log-factorials reachable
    // under the cap. It dominates smaller sums at every future cut.
    fn prefixes(
        &self,
        days: usize,
        budget: u128,
        upper: bool,
        span: usize,
    ) -> Vec<Option<(i128, usize)>> {
        let cap = budget as i128 * if upper { self.unit.lo } else { self.unit.hi };
        let mut best = vec![None; days + 1];
        best[0] = Some((0i128, 0usize));
        for u in 0..days {
            let Some((credit, _)) = best[u] else {
                continue;
            };
            for (v, slot) in best.iter_mut().enumerate().skip(u + 1).take(span) {
                let (open, closed, gain) = self.edge(u, v, upper);
                if open > credit + cap {
                    // Later open prefixes contain at least one
                    // more full day's possible orderings.
                    break;
                }
                if closed <= credit + cap && slot.is_none_or(|(prior, _)| credit + gain > prior) {
                    *slot = Some((credit + gain, u));
                }
            }
        }
        best
    }

    fn feasible(&self, days: usize, budget: u128, upper: bool) -> Option<Vec<usize>> {
        let best = self.prefixes(days, budget, upper, days);
        let mut v = days;
        let mut lengths = vec![];
        while v > 0 {
            let (_, u) = best[v]?;
            lengths.push(v - u);
            v = u;
        }
        lengths.reverse();
        Some(lengths)
    }

    // Independent forward replay of all individual checkpoints.
    fn peak(&self, batches: &[usize], upper: bool) -> (u128, usize, usize) {
        let (mut t, mut settled) = (0, 0);
        let mut peak = (0, 0, 0);
        let day = if upper {
            self.tile_sum.lo
        } else {
            self.tile_sum.hi
        };
        for &width in batches {
            for elapsed in 1..=width {
                t += 1;
                let numerator = if upper {
                    self.totals[t].hi
                } else {
                    self.totals[t].lo
                };
                let open = if elapsed == width {
                    settled += if upper {
                        self.totals[width].lo
                    } else {
                        self.totals[width].hi
                    };
                    0
                } else {
                    elapsed
                };
                let score = self.bits(numerator - settled - open as i128 * day, upper);
                if score > peak.0 {
                    peak = (score, t, open);
                }
            }
        }
        peak
    }

    fn optimum(&self, days: usize, upper: bool, mut lo: u128, mut hi: u128) -> (u128, Vec<usize>) {
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.feasible(days, mid, upper).is_some() {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        let steps = self.feasible(days, lo, upper).expect("witness");
        assert!(lo == 0 || self.feasible(days, lo - 1, upper).is_none());
        assert_eq!(self.peak(&steps, upper).0, lo);
        (lo, steps)
    }

    pub fn certificate(&self, days: usize) -> Certificate {
        assert!(days > 0 && days < self.totals.len());
        let fixed = |w: usize| {
            (0..days)
                .step_by(w)
                .map(|i| w.min(days - i))
                .collect::<Vec<_>>()
        };
        let (fixed_bits, fixed_width_days) = (1..=days)
            .map(|w| (self.peak(&fixed(w), true).0, w))
            .min()
            .unwrap();
        let fixed_lower = (1..=days)
            .map(|w| self.peak(&fixed(w), false).0)
            .min()
            .unwrap();
        assert!(fixed_lower <= fixed_bits);
        let (lower, witness) = self.optimum(days, false, 0, fixed_bits);
        let (upper, batches) = self.optimum(days, true, lower, self.peak(&witness, true).0);
        // Simpler policy: keep extending the next batch while both
        // its last open cut and the immediate close fit.
        let greedy = self.longest(days, upper).unwrap();
        assert!(self.peak(&greedy, true).0 <= upper);
        let (_, peak_day, open_days) = self.peak(&batches, true);
        let daily_rise = self.bits(
            self.totals[days].hi - self.totals[days - 1].lo - self.tile_sum.lo,
            true,
        );
        Certificate {
            lower,
            upper,
            daily_rise,
            batches,
            peak_day,
            open_days,
            fixed_width_days,
            fixed_lower,
            fixed_bits,
            daily_bits: self.peak(&fixed(1), true).0,
            last_close_bits: self.peak(&[days], true).0,
        }
    }

    fn longest(&self, days: usize, limit: u128) -> Option<Vec<usize>> {
        let mut u = 0;
        let mut credit = 0;
        let mut batches = vec![];
        while u < days {
            let mut end = None;
            for v in u + 1..=days {
                let (a, b, c) = self.edge(u, v, true);
                if self.bits(a.max(b) - credit, true) > limit {
                    break;
                }
                end = Some((v, c));
            }
            let (v, c) = end?;
            batches.push(v - u);
            credit += c;
            u = v;
        }
        Some(batches)
    }

    pub fn first_excluded(&self, days: usize, copies: u128) -> Option<usize> {
        let budget = 8 * RAM / copies;
        let easy = self.prefixes(days, budget, false, days);
        let first = (1..=days).find(|&n| {
            easy[n].is_none() && self.feasible(n, budget + n as u128, false).is_none()
        })?;
        assert!(self.feasible(first - 1, budget, true).is_some());
        Some(first)
    }

    fn min_span(&self, days: usize, bits: u128) -> Option<usize> {
        let fits = |span| self.prefixes(days, bits + days as u128, false, span)[days].is_some();
        if !fits(days) {
            return None;
        }
        let (mut lo, mut hi) = (0, days);
        while lo + 1 < hi {
            let mid = (lo + hi) / 2;
            if fits(mid) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        assert!(fits(hi) && !fits(lo));
        assert!(self.prefixes(days, bits, true, hi)[days].is_some());
        Some(hi)
    }
}

pub struct Horizons {
    pub two: Certificate,
    pub ten: Certificate,
    pub report: Value,
}

pub fn horizons(tile: Tile) -> Horizons {
    let days = |pb: u128| (1801 * (pb * 1_000_000_000 - 8_640_000) / DAY) as usize;
    let cal = Calendar::new(days(10), tile);
    let two = cal.certificate(days(2));
    let ten = cal.certificate(days(10));
    let report = json!({"offset_bytes":tile.bytes,"slots":tile.slots,"tile":tile.size,
        "day_pages":tile.pages,"two":two.report(),"ten":ten.report(),
        "two_shortest_max_batch":cal.min_span(days(2),8*RAM),
        "two_shortest_max_batch_one_xor":cal.min_span(days(2),8*RAM*5/7),
        "first_excluded_single":cal.first_excluded(days(10),1),
        "first_excluded_four":cal.first_excluded(days(10),4)});
    Horizons { two, ten, report }
}
