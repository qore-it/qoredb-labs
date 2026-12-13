use super::{Calendar, Layout, Load};
use Layout::*;
use serde::Serialize;

const DAY: u128 = 86_400;
const WEEK: u128 = 7 * DAY;
const AUDIT: u128 = 30 * DAY;
const M: u128 = 1_000_000;
// Preserve fractional bytes across splitting, rotation and all helper choices.
const Q: u128 = 26880;
const TARGET: u128 = 500 * M;

impl Layout {
    pub fn nodes(self) -> u128 {
        if matches!(self, Triple4 | Pair4) {
            4
        } else {
            8
        }
    }

    fn fraction(self) -> u128 {
        // Stored per node, in 640ths of an entire cold history.
        match self {
            Triple4 => 480,
            Pair4 => 320,
            Triple8 => 240,
            Scalar8 | Array8 => 128,
            Local8 => 135,
        }
    }

    fn access(self, demand: Load) -> u128 {
        // Raw packets per query page, in 64ths.
        match (self, demand) {
            (_, Load::Scan) | (Triple4 | Triple8, _) => 64,
            (Pair4, _) => 96,
            (Scalar8, _) => 128,
            (Array8, _) => 144,
            (Local8, Load::Uniform) => 139,
            (Local8, Load::Skew) => 74,
            (Local8, Load::Shifted) => 144,
        }
    }

    fn worst(self) -> u128 {
        match self {
            Triple8 | Triple4 => 1,
            Pair4 => 2,
            Scalar8 => 5,
            Array8 | Local8 => 6,
        }
    }

    // (one fast, slow) in Qths of a byte over the entire repair window.
    fn flow(self, r: u128, budget: u128) -> (u128, u128) {
        match self {
            Triple4 | Triple8 => {
                let n = self.nodes();
                let load = 3 * r / n;
                let mandatory = r / if n == 4 { 4 } else { 56 };
                let x = (load / (n - 2)).min(budget).max(mandatory);
                ((load - x) / (n - 3), x)
            }
            Pair4 => (r / 2, r / 2),
            Scalar8 => {
                let x = (r / 6).min(budget);
                ((r - x).div_ceil(5), x)
            }
            Array8 => {
                let x = (r / 10).min(budget);
                (r / 5 - x, x)
            }
            Local8 => {
                let (fast, slow) = Triple8.flow(r / 16, budget / 16);
                let (other, last) = Array8.flow(15 * r / 16, 15 * budget / 16);
                (fast + other, slow + last)
            }
        }
    }
}

#[derive(Debug, Serialize, PartialEq)]
pub(super) struct Bill {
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

#[derive(Clone, Copy)]
pub(super) struct Service<'a> {
    pub p: &'a Calendar,
    pub layout: Layout,
    pub slow: u128,
    pub demand: Load,
}

fn query(packets: u128, extra: u128) -> u128 {
    (200 * M * (64 * 16 + packets * (4160 + extra))).div_ceil(4096 * 64)
}

impl Calendar {
    fn cold(&self, body: u64) -> (u128, u128) {
        let per_frame = u128::from(body) + self.growth / 100 - M + 3907;
        let g = (100 * per_frame * 4160).div_ceil(4096);
        (g, g * (self.history_bytes / self.growth - DAY))
    }

    fn live_reads(&self) -> u128 {
        self.reads_bps - self.repair_bps - self.audit_bps + self.growth - 200 * M
    }

    fn live_writes(&self) -> u128 {
        self.writes_bps - self.repair_bps
    }

    // Free balanced four-domain designer with only two helpers left.
    pub fn lower(&self, body: u64) -> u128 {
        let (g, c) = self.cold(body);
        let h = self.growth * DAY;
        let base = self.live_reads() + self.live_writes() + 200 * M;
        // At a<2/3 the two helpers transfer at least 2(1-a), above it at least a.
        [3, 4, 6]
            .into_iter()
            .map(|a| {
                let b = a.max(12 - 2 * a);
                let den = 6 * 30 * WEEK;
                let total = base * den
                    + 4 * a * g * 30 * WEEK
                    + 4 * (6 * h + a * c) * 7
                    + (12 * h + (a + b) * c) * 30;
                total.div_ceil(den)
            })
            .min()
            .unwrap()
    }

    pub fn cap(&self) -> u128 {
        self.pb * 4000 * M
    }
}

impl Service<'_> {
    pub fn bill(self, body: u64) -> Bill {
        let p = self.p;
        let (g, c) = p.cold(body);
        let h = p.growth * DAY;
        let l = self.layout;
        let a = l.fraction();
        let n = l.nodes();
        let d = n - 2;
        let lane = p.pb * 800 * M;
        let slow = lane * self.slow / 100;
        let hot_slow = if d == 2 { h / 2 } else { 0 };
        let budget = (slow * WEEK - hot_slow) * Q;
        let cold = c.max(((TARGET * WEEK - h) * 640).div_ceil(a));
        let (f, s) = l.flow(cold * Q, budget);
        let link = [
            (f + h * Q / 2).div_ceil(WEEK * Q),
            (s + hot_slow * Q).div_ceil(WEEK * Q),
        ];
        let cold_read = [f.div_ceil(WEEK * Q), s.div_ceil(WEEK * Q)];
        let ingress = (d - 1) * cold_read[0] + cold_read[1] + h.div_ceil(WEEK);
        let restore = (640 * h + a * cold).div_ceil(WEEK * 640);
        let share = (a * c).div_ceil(640);
        let archive = (a * g).div_ceil(640);
        let stored = 4 * h + n * share;
        let audit = stored.div_ceil(AUDIT);
        let target = restore + archive + p.growth;
        let write = p.live_writes() + n * archive + restore;
        let fixed = p.live_reads() + ingress + audit;
        let cap = p.cap();
        let endpoint = p.pb * 1280 * M;
        let credit = [f, s].map(|rate| (rate * c / (cold * Q * AUDIT)).min(share / AUDIT));
        let common = u8::from(link[0] > lane)
            | (u8::from(link[1] > slow) << 1)
            | (u8::from(ingress > p.pb * 1800 * M) << 2)
            | (u8::from(target > p.pb * 1920 * M) << 3);
        let pair = p.live_reads().div_ceil(2) + h.div_ceil(AUDIT);
        let source_cost = |q: u128| {
            let extra = q.div_ceil(d) + share.div_ceil(AUDIT);
            [
                link[0] + pair + extra,
                link[1] + if d == 2 { pair } else { 0 } + extra,
            ]
        };
        let resource = |q: u128, sharing: bool| {
            let saved = if sharing { credit } else { [0; 2] };
            let src = source_cost(q);
            let spent = fixed + q + write - (d - 1) * saved[0] - saved[1];
            common
                | (u8::from(src[0] - saved[0] > endpoint) << 4)
                | (u8::from(src[1] - saved[1] > endpoint) << 5)
                | (u8::from(spent > cap) << 6)
        };
        let ratio = l.access(self.demand);
        let q = query(ratio, 0);
        let read = fixed + q;
        let blockers = resource(q, false);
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
            overlap: resource(q, true) == 0,
            uncached: resource(
                query(ratio, if self.demand == Load::Scan { 0 } else { 4096 }),
                false,
            ) == 0,
            worst: resource(query(l.worst() * 64, 0), false) == 0,
            all_local: resource(query(if l == Local8 { 64 } else { ratio }, 0), false) == 0,
        }
    }
}
