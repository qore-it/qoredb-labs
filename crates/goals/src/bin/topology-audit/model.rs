//! Reconstruct a window as stripes of native and fallback repairs.

use serde::Deserialize;
use serde_json::{Value, json};

pub const DAY: u128 = 86_400;
pub const WEEK: u128 = 7 * DAY;
pub const AUDIT: u128 = 30 * DAY;
pub const M: u128 = 1_000_000;
const SCALE: u128 = 16 * 7 * 6 * 5 * 32;
pub const TARGET: u128 = 500 * M;
pub const MAX_BODY: u64 = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Triple4,
    Pair4,
    Triple8,
    Scalar8,
    Array8,
    Local8,
}

pub const LAYOUTS: [Layout; 6] = [
    Layout::Triple4,
    Layout::Pair4,
    Layout::Triple8,
    Layout::Scalar8,
    Layout::Array8,
    Layout::Local8,
];

impl Layout {
    pub fn name(self) -> &'static str {
        match self {
            Layout::Triple4 => "Triple4",
            Layout::Pair4 => "Pair4",
            Layout::Triple8 => "Triple8",
            Layout::Scalar8 => "Scalar8",
            Layout::Array8 => "Array8",
            Layout::Local8 => "Local8",
        }
    }

    pub fn nodes(self) -> u128 {
        match self {
            Layout::Triple4 | Layout::Pair4 => 4,
            _ => 8,
        }
    }

    fn storage(self) -> (u128, u128) {
        match self {
            Layout::Triple4 | Layout::Triple8 => (3, self.nodes()),
            Layout::Pair4 => (1, 2),
            Layout::Scalar8 | Layout::Array8 => (1, 5),
            Layout::Local8 => (3 * 5 + 15 * 8, 16 * 8 * 5),
        }
    }

    fn fetches(self, demand: Load) -> u128 {
        let coded = match (self, demand) {
            (_, Load::Scan) => 0,
            (Layout::Local8, Load::Skew) => 2,
            (Layout::Local8, Load::Uniform) => 15,
            _ => 16,
        };
        // Over 16 groups of eight pages, two unavailable roles per rotation.
        128 + 8 * coded * 2 * (self.worst() - 1) / self.nodes()
    }

    /// Worst-case simultaneous packet reads for one query page.
    fn worst(self) -> u128 {
        match self {
            Layout::Triple8 | Layout::Triple4 => 1,
            Layout::Pair4 => 2,
            Layout::Scalar8 => 5,
            Layout::Array8 | Layout::Local8 => 6,
        }
    }

    fn assign(self, volume: u128, quota: u128) -> [u128; 2] {
        match self {
            Layout::Triple4 | Layout::Triple8 => {
                let n = self.nodes();
                let unit = 6 * volume / (n * (n - 1) * (n - 2));
                let flexible = (n - 3) * unit / 2;
                let moved = flexible.saturating_sub(quota.saturating_sub(unit));
                [unit + flexible + moved / (n - 3), unit + flexible - moved]
            }
            Layout::Pair4 => [volume / 2; 2],
            Layout::Scalar8 => {
                let rotated = volume.min(6 * quota);
                [rotated / 6 + (volume - rotated) / 5, rotated / 6]
            }
            Layout::Array8 => {
                let selected = volume.min(10 * quota);
                [selected / 10 + (volume - selected) / 5, selected / 10]
            }
            Layout::Local8 => {
                let direct = Layout::Triple8.assign(volume / 16, quota / 16);
                let coded = Layout::Array8.assign(volume - volume / 16, quota - quota / 16);
                [direct[0] + coded[0], direct[1] + coded[1]]
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Load {
    Scan,
    Uniform,
    Skew,
    Shifted,
}

pub const LOADS: [Load; 4] = [Load::Scan, Load::Uniform, Load::Skew, Load::Shifted];

impl Load {
    pub fn name(self) -> &'static str {
        match self {
            Load::Scan => "Scan",
            Load::Uniform => "Uniform",
            Load::Skew => "Skew",
            Load::Shifted => "Shifted",
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Calendar {
    pub id: u64,
    pub pb: u128,
    pub history_bytes: u128,
    pub growth: u128,
    pub reads_bps: u128,
    pub writes_bps: u128,
    pub audit_bps: u128,
    pub repair_bps: u128,
    pub probe: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bill {
    pub body: u64,
    pub stored: u128,
    pub read: u128,
    pub write: u128,
    pub query: u128,
    pub link: [u128; 2],
    pub source: [u128; 2],
    pub credit: [u128; 2],
    pub ingress: u128,
    pub target: u128,
    pub restore: u128,
    pub blockers: u8,
    pub directional: bool,
    pub overlap: bool,
    pub uncached: bool,
    pub worst: bool,
    pub all_local: bool,
}

fn num(value: u128) -> Value {
    Value::from(u64::try_from(value).expect("billed quantity fits u64"))
}

impl Bill {
    /// Same field names and widths as the producer's serialized bill.
    pub fn value(&self) -> Value {
        json!({
            "body": Value::from(self.body),
            "stored": num(self.stored),
            "read": num(self.read),
            "write": num(self.write),
            "query": num(self.query),
            "link": json!([num(self.link[0]), num(self.link[1])]),
            "source": json!([num(self.source[0]), num(self.source[1])]),
            "credit": json!([num(self.credit[0]), num(self.credit[1])]),
            "ingress": num(self.ingress),
            "target": num(self.target),
            "restore": num(self.restore),
            "blockers": Value::from(self.blockers),
            "directional": self.directional,
            "overlap": self.overlap,
            "uncached": self.uncached,
            "worst": self.worst,
            "all_local": self.all_local,
        })
    }
}

#[derive(Clone, Copy)]
pub struct Service<'a> {
    pub p: &'a Calendar,
    pub layout: Layout,
    pub slow: u128,
    pub demand: Load,
}

impl Calendar {
    /// Growth per second and resulting cold history.
    pub fn cold(&self, body: u64) -> (u128, u128) {
        let index = (16 * M).div_ceil(4096);
        let raw = self.growth - (M - u128::from(body)) * 100 + index * 100;
        let g = raw + raw.div_ceil(64);
        (g, g * (self.pb * 10_000_000 - DAY))
    }

    pub fn live_reads(&self) -> u128 {
        self.reads_bps + self.growth - (200 * M + self.repair_bps + self.audit_bps)
    }

    pub fn live_writes(&self) -> u128 {
        self.writes_bps - self.repair_bps
    }

    pub fn cap(&self) -> u128 {
        self.pb * 4_000 * M
    }

    /// Four-domain lower bound over every balanced share 1/2 <= a <= 1.
    pub fn lower(&self, body: u64) -> u128 {
        let (g, c) = self.cold(body);
        let h = self.growth * DAY;
        let fixed = self.live_reads() + self.live_writes() + 200 * M;
        // Every term grows above 2/3. Below it the objective is affine.
        let repair = 30;
        let scan = 7;
        let span = 210 * DAY;
        let common = (2 * repair + 4 * scan) * h;
        let half = 2 * g * span + 2 * scan * c;
        let a = (2 * half + 3 * repair * c + 2 * common).div_ceil(2 * span);
        let b = (4 * half + 4 * repair * c + 3 * common).div_ceil(3 * span);
        fixed + a.min(b)
    }
}

fn query(fetches: u128, uncached: bool) -> u128 {
    let io = if uncached { 8256 } else { 4160 };
    ((128 * 16 + io * fetches) * 200 * M).div_ceil(128 * 4096)
}

impl Service<'_> {
    pub fn bill(self, body: u64) -> Bill {
        let p = self.p;
        let (g, c) = p.cold(body);
        let h = p.growth * DAY;
        let layout = self.layout;
        let (a, b) = layout.storage();
        let n = layout.nodes();
        let d = n - 2;
        let lane = p.pb * 800 * M;
        let slow_lane = lane * self.slow / 100;
        let hot = [h / 2, if d == 2 { h / 2 } else { 0 }];
        let share = (c * a).div_ceil(b);
        let restore = (share + h).div_ceil(WEEK).max(TARGET);
        let volume = if (share + h) < TARGET * WEEK {
            ((TARGET * WEEK - h) * b).div_ceil(a)
        } else {
            c
        };
        let traffic = layout.assign(volume * SCALE, (slow_lane * WEEK - hot[1]) * SCALE);
        let link = std::array::from_fn(|i| (traffic[i].div_ceil(SCALE) + hot[i]).div_ceil(WEEK));
        let inbound = traffic.map(|v| v.div_ceil(SCALE * WEEK));
        let ingress = inbound[0] * (n - 3) + inbound[1] + h.div_ceil(WEEK);
        let archive = (a * g).div_ceil(b);
        let stored = 4 * h + n * share;
        let audit = stored.div_ceil(AUDIT);
        let target = restore + archive + p.growth;
        let write = p.live_writes() + n * archive + restore;
        let fixed = p.live_reads() + ingress + audit;
        let cap = p.cap();
        let endpoint = p.pb * 1_280 * M;
        let credit = traffic.map(|v| (v * c / volume / SCALE).min(share) / AUDIT);
        let source_cost = |q: u128| {
            std::array::from_fn::<_, 2, _>(|i| {
                let other = if hot[i] == 0 {
                    0
                } else {
                    p.live_reads().div_ceil(2) + h.div_ceil(AUDIT)
                };
                share.div_ceil(AUDIT) + q.div_ceil(d) + other + link[i]
            })
        };
        let resource = |q: u128, saved: [u128; 2]| {
            let s = source_cost(q);
            let limits = [
                lane,
                slow_lane,
                p.pb * 1800 * M,
                p.pb * 1920 * M,
                endpoint,
                endpoint,
                cap,
            ];
            let needs = [
                link[0],
                link[1],
                ingress,
                target,
                s[0] - saved[0],
                s[1] - saved[1],
                fixed + write + q - saved[1] - (n - 3) * saved[0],
            ];
            needs
                .into_iter()
                .zip(limits)
                .rev()
                .fold(0u8, |bits, (need, limit)| bits * 2 + u8::from(need > limit))
        };
        let ratio = layout.fetches(self.demand);
        let q = query(ratio, false);
        let read = fixed + q;
        let blockers = resource(q, [0, 0]);
        Bill {
            body,
            stored,
            read,
            write,
            query: q,
            link,
            source: source_cost(q),
            credit,
            ingress,
            target,
            restore,
            blockers,
            directional: blockers & 63 == 0 && read.max(write) <= cap,
            overlap: resource(q, credit) == 0,
            uncached: resource(query(ratio, self.demand != Load::Scan), [0, 0]) == 0,
            worst: resource(query(layout.worst() * 128, false), [0, 0]) == 0,
            all_local: resource(
                query(if layout == Layout::Local8 { 128 } else { ratio }, false),
                [0, 0],
            ) == 0,
        }
    }
}

/// Largest body fraction in `0..=MAX_BODY` that still passes, if any.
pub fn ceiling(mut test: impl FnMut(u64) -> bool) -> Option<u64> {
    if !test(0) {
        return None;
    }
    let mut best = 0;
    for bit in (0..20).rev() {
        let next = best | (1 << bit);
        if next <= MAX_BODY && test(next) {
            best = next;
        }
    }
    Some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calendar() -> Calendar {
        Calendar {
            id: 0,
            pb: 2,
            history_bytes: 2_060_480_000_000_000,
            growth: 103_024_000,
            reads_bps: 7_639_961_143,
            writes_bps: 3_852_822_456,
            audit_bps: 3_179_753_087,
            repair_bps: 3_406_878_307,
            probe: true,
        }
    }

    #[test]
    fn inverse_domain_includes_both_endpoints_and_impossible() {
        for wanted in [None, Some(0), Some(499_999), Some(MAX_BODY)] {
            assert_eq!(ceiling(|n| Some(n) <= wanted), wanted);
        }
    }

    #[test]
    fn normal_scan_and_worst_shortcuts_are_distinct() {
        let p = calendar();
        let svc = Service {
            p: &p,
            layout: Layout::Triple4,
            slow: 100,
            demand: Load::Scan,
        };
        let scan = svc.bill(MAX_BODY);
        assert_eq!(scan.query, 203_906_250);
        let pair = Service {
            layout: Layout::Pair4,
            demand: Load::Uniform,
            ..svc
        }
        .bill(MAX_BODY);
        assert_eq!(pair.query, 305_468_750);
        assert!(pair.query > scan.query);
    }

    #[test]
    fn fast_and_slow_links_are_directional() {
        let p = calendar();
        let svc = Service {
            p: &p,
            layout: Layout::Array8,
            slow: 25,
            demand: Load::Uniform,
        };
        let bill = svc.bill(MAX_BODY);
        assert!(bill.link[0] > bill.link[1]);
        assert_eq!(bill.credit[0], bill.credit[1]);
    }

    #[test]
    fn lower_four_domain_min_respects_the_capacity_ceiling() {
        let p = calendar();
        assert!(p.lower(MAX_BODY) > p.cap());
        let limit = ceiling(|body| p.lower(body) <= p.cap()).expect("a fitting body");
        assert!(p.lower(limit) <= p.cap());
        assert!(p.lower(limit + 1) > p.cap());
    }
}
