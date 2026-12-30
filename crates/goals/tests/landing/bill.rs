use super::{
    WEEK,
    calendar::{DAY, Tile},
    ledger::{Params, RECEIPT_CHECKS, SECTOR_BYTES},
    planes::{self, Code, Fixed, UNIT, scaled},
};
use serde_json::{Value, json};

#[derive(Clone, Copy, Default, Debug)]
pub struct Work {
    pub stage: u128,
    pub read: u128,
    pub permanent: u128,
}

fn settled(days: u128) -> u128 {
    (DAY * days).div_ceil(21) * 512
}

impl Work {
    fn combined(self, other: Self) -> Self {
        Self {
            stage: self.stage + other.stage,
            read: self.read + other.read,
            permanent: self.permanent + other.permanent,
        }
    }
    fn close(days: u128, size: u128) -> Self {
        Self {
            stage: 0,
            read: (days - 1) * size,
            permanent: settled(days),
        }
    }
    fn weekly_floor(days: u128, size: u128) -> Self {
        // Require only the closing group. Give away any other cohorts
        // intersecting this seven-day window.
        Self {
            stage: (days - 1).min(6) * size,
            ..Self::close(days, size)
        }
    }
    fn report(self) -> Value {
        json!({"landing_writes":self.stage,"input_reads":self.read,"settled_writes":self.permanent})
    }
}

// Never choose a new protection layout after observing the loss.
struct Line {
    point: u8,
    target: Code,
    stage: Code,
    outcome: Code,
    fixed: [u128; 5],
    peak: u128,
    // Cost of a byte restored/audited in the landing plane.
    retained: [u128; 5],
}

impl Line {
    fn rate(&self, work: Work) -> u128 {
        self.peak
            + self.target.output(work.permanent)
            + self.stage.output(work.stage)
            + scaled(work.read, 604800)
    }
    fn layout(&self) -> Value {
        json!([
            self.point,
            self.target.name(),
            self.stage.name(),
            self.outcome.name()
        ])
    }
}

pub struct Panel {
    lines: Vec<Line>,
    cap: u128,
    nav: u128,
    n: u128,
}

impl Panel {
    pub fn build(p: &Params, f: &Fixed, direct: bool) -> Self {
        let codes = planes::codes(true);
        let mut lines = Vec::new();
        let capsule_costs = codes
            .iter()
            .map(|c| {
                let rate = c.retained(p, 104 * f.n);
                rate.map(|v| v + c.output(104 * WEEK))
            })
            .collect::<Vec<_>>();
        for &target in &codes {
            let stock = target.retained(p, f.n.div_ceil(21) * 512);
            for &stage in &codes {
                let mut best = u128::MAX;
                let mut winner = None;
                let mut base = stock;
                for (i, x) in base.iter_mut().enumerate() {
                    let probes = if direct {
                        1
                    } else {
                        target.probes[i].max(stage.probes[i])
                    };
                    *x += probes * RECEIPT_CHECKS * SECTOR_BYTES * UNIT;
                }
                for (&outcome, capsule) in codes.iter().zip(&capsule_costs) {
                    for &(point, other) in &f.without_receipts {
                        let fixed = std::array::from_fn(|c| other[c] + base[c] + capsule[c]);
                        let peak = *fixed.iter().max().unwrap();
                        if peak < best {
                            best = peak;
                            winner = Some((fixed, point, outcome));
                        }
                    }
                }
                let (fixed, point, outcome) = winner.unwrap();
                lines.push(Line {
                    point,
                    target,
                    stage,
                    outcome,
                    fixed,
                    peak: best,
                    retained: stage.retained(p, 1),
                });
            }
        }
        assert_eq!(lines.len(), 44 * 44);
        Self {
            lines,
            cap: f.cap,
            nav: f.nav,
            n: f.n,
        }
    }

    fn summarize(&self, line: &Line, work: Work) -> Value {
        let rate = line.rate(work);
        let joint = rate + self.nav;
        let spare = self.cap.saturating_sub(joint);
        let max_bytes = spare / (scaled(2, 86_400));
        let extra_retry = (0..5)
            .map(|c| {
                let probes =
                    line.target.probes[c].max(line.stage.probes[c]) + 2 * line.outcome.probes[c];
                let fixed = joint - line.peak + line.fixed[c];
                self.cap.saturating_sub(fixed) / (probes * SECTOR_BYTES * UNIT)
            })
            .min()
            .unwrap();
        assert!(
            joint > self.cap
                || (joint + scaled(2 * max_bytes, 86_400) <= self.cap
                    && joint + scaled(2 * (max_bytes + 1), 86_400) > self.cap)
        );
        json!({"layout":line.layout(),"inputs":work.report(),
            "base_bps":rate.div_ceil(UNIT),"with_clock_bps":joint.div_ceil(UNIT),
            "joint_spare_bps":(self.cap/UNIT) as i64-joint.div_ceil(UNIT) as i64,
            "max_daily_extra_write_with_check":max_bytes,
            "max_extra_straddling_retries_per_second_at_layout":extra_retry,
            "bytes_per_search_if_nothing_else":spare/(100*UNIT)})
    }

    fn best(&self, work: Work) -> &Line {
        self.lines
            .iter()
            .min_by_key(|line| line.rate(work))
            .unwrap()
    }
    fn span(&self, size: u128, clock: bool, waive: bool) -> Value {
        let price = |days| {
            let mut work = Work::weekly_floor(days, size);
            if waive {
                work.read = 0;
            }
            self.best(work).rate(work) + if clock { self.nav } else { 0 }
        };
        if price(1) > self.cap {
            return json!({"max_days":0,"next_bps":price(1).div_ceil(UNIT)});
        }
        let (mut lo, mut hi) = (1, 2);
        while price(hi) <= self.cap {
            lo = hi;
            hi *= 2;
        }
        while lo + 1 < hi {
            let mid = (lo + hi) / 2;
            if price(mid) <= self.cap {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        assert!(price(lo) <= self.cap && price(lo + 1) > self.cap);
        json!({"max_days":lo,"last_bps":price(lo).div_ceil(UNIT),"next_bps":price(lo+1).div_ceil(UNIT)})
    }

    pub fn price(&self, tile: Tile, batches: &[usize], cells: &[u128]) -> Value {
        let size = tile.pages * 512;
        let smooth = Work {
            stage: 7 * size,
            read: 7 * size,
            permanent: 7 * settled(1),
        };
        let mut calendar = vec![];
        for &days in batches {
            calendar.extend(std::iter::repeat_n(
                Work {
                    stage: size,
                    ..Work::default()
                },
                days - 1,
            ));
            calendar.push(Work::close(days as u128, size));
        }
        let windows = calendar
            .windows(7)
            .map(|w| w.iter().copied().fold(Work::default(), Work::combined))
            .collect::<Vec<_>>();
        let (peak, at, chosen) = self
            .lines
            .iter()
            .enumerate()
            .map(|(i, line)| {
                let (rate, cut) = windows
                    .iter()
                    .enumerate()
                    .map(|(j, &w)| (line.rate(w), j))
                    .max()
                    .unwrap();
                (rate, cut, i)
            })
            .min()
            .unwrap();
        let line = &self.lines[chosen];
        let work = windows[at];
        assert_eq!(peak, line.rate(work));
        assert_eq!(calendar.len(), cells.len());
        let updates = cells
            .windows(7)
            .map(|w| scaled(2 * w.iter().sum::<u128>(), 604800))
            .collect::<Vec<_>>();
        let with_route = self
            .lines
            .iter()
            .map(|l| {
                windows
                    .iter()
                    .zip(&updates)
                    .map(|(&w, r)| l.rate(w) + r)
                    .max()
                    .unwrap()
            })
            .min()
            .unwrap();
        assert!(with_route >= peak);
        // Stress the SAME placement. The maximum temporary extent
        // coexists with a full permanent stock during a checked handoff.
        let staged = (*batches.iter().max().unwrap() as u128 - 1) * size;
        // The existing all-sources helper check covers 144N + 512 B.
        assert!(104 * self.n + self.n.div_ceil(21) * 512 + staged <= 144 * self.n + 512);
        let extra = (0..5)
            .map(|c| line.fixed[c] + line.retained[c] * staged)
            .max()
            .unwrap()
            - line.peak;
        let overlap_bytes = (staged * line.stage.copies).div_ceil(UNIT);
        let seal_bytes = 32 * ((self.n * 104).div_ceil(512) + self.n.div_ceil(21) + staged / 512);
        json!({"bulk":self.summarize(self.best(smooth),smooth),
            "witness_week":self.summarize(line,work),"ends_on_day":at+7,
            "peak_raw_landing_bytes":staged,"peak_protected_landing_bytes":overlap_bytes,
            "best_with_daily_prefix_write_and_check_bps":(with_route+self.nav).div_ceil(UNIT),
            "same_layout_overlap_stress_bps":(peak+extra+self.nav).div_ceil(UNIT),
            "resident_if_one_digest_per_sector":seal_bytes,
            "closing_week":self.span(size,true,false),
            "without_clock":self.span(size,false,false),
            "free_conversion_input":self.span(size,true,true)})
    }
}
