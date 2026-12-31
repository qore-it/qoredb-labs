//! Equal daily visits in scoped arenas. Folds are local, not calendar barriers.
use super::{
    DAY, WEEK,
    calendar::{self, Plan},
};
use serde_json::{Value, json};

pub const RAM: u128 = 2_048_000_000_000;
const HORIZON: u128 = 56;

#[derive(Clone, Copy)]
pub struct Geometry {
    pub h: u32,
    pub ordinal: u128,
    pub b: u128,
    pub arenas: u128,
    pub n: u128,
    pub extra: u128,
    pub a: u128,
}

#[derive(Clone, Copy)]
pub struct Tariff {
    pub name: &'static str,
    pub bits: u128,
    pub literal: bool,
    pub pin: u128,
}

impl Tariff {
    const fn new(name: &'static str, bits: u128, literal: bool, pin: u128) -> Self {
        Self {
            name,
            bits,
            literal,
            pin,
        }
    }
}
pub const TEST: Tariff = Tariff::new("test_only", 17, true, 0);
pub const STREAM: Tariff = Tariff::new("stream", 64, true, 0);
pub const BOUND: Tariff = Tariff::new("bound_stream", 64, true, 64);
pub const PILOT: Tariff = Tariff::new("free_base", 64, false, 0);
pub const MENU: [Tariff; 4] = [TEST, STREAM, BOUND, PILOT];

pub fn grid(frames: u128) -> Vec<Geometry> {
    let mut out = vec![];
    for (h, m) in [(16, 40), (24, 12_000), (32, 2_880_000), (40, 8_640_000)] {
        let capacity = 1u128 << h;
        let arenas = 1801 * m;
        let n = frames / m;
        let extra = 1801 * (frames % m);
        let a = DAY / arenas;
        for group in [1351, 450] {
            let slots = group * m;
            assert!(slots <= capacity);
            assert_eq!(slots * a, group * 8_640_000);
            assert_eq!(slots * n + group * (frames % m), frames * group);
        }
        assert!(extra < arenas && n > 0 && a * arenas * 7 == WEEK);
        assert!(n + 1 + HORIZON * a < 1u128 << (128 - h));
        for ordinal in [6, 8] {
            let b = 504 / (u128::from(128 - h) / 8 + ordinal);
            assert!(1801 * frames + (HORIZON + 1) * DAY < 1u128 << (8 * ordinal));
            assert!((u128::from(128 - h) / 8 - 1) * b < 337);
            out.push(Geometry {
                h,
                ordinal,
                b,
                arenas,
                n,
                extra,
                a,
            });
        }
    }
    out
}

impl Geometry {
    pub fn names(self) -> u128 {
        self.n * self.arenas + self.extra
    }
    pub fn pages(self, days: u128) -> u128 {
        let n = self.n + days * self.a;
        (self.arenas - self.extra) * n.div_ceil(self.b) + self.extra * (n + 1).div_ceil(self.b)
    }
    pub fn suffix(self) -> u128 {
        u128::from(128 - self.h) / 8
    }
    pub fn cuts(self) -> u128 {
        (self.pages(0) - self.arenas) * self.suffix()
    }
    pub fn start(self, t: Tariff) -> u128 {
        t.pin * self.arenas + if t.literal { self.cuts() } else { 0 }
    }

    // Independent of directory size: in each interval every arena
    // receives the same number of names. Count any installation, not
    // just the folds. Allow all pending names there to leave together.
    pub fn publications(self) -> Plan {
        let rounds = self.a.min(3);
        assert!(self.a.is_multiple_of(rounds));
        let mut caps = vec![DAY / (self.a / rounds); (7 * rounds) as usize];
        *caps.last_mut().unwrap() = 0;
        calendar::schedule(self.arenas, &caps)
    }

    // A cold unreplaced name needs a rule. A folded one needs its
    // share of a base page. Grant the incomplete last page in every arena.
    pub fn plan(self, t: Tariff, days: u128, budget: u128) -> Option<Plan> {
        assert!(days <= HORIZON && days.is_multiple_of(7));
        let left = 8 * budget.checked_sub(self.start(t))?;
        let init_limit = left / t.bits;
        let spare = 8 * (budget - t.pin * self.arenas);
        let cut = if t.literal { 8 * self.suffix() } else { 0 };
        let net = self.b * t.bits - cut;
        assert!(net > 0);
        let mut caps = vec![];
        for day in 1..=days {
            let pending = if day % 7 == 0 { 0 } else { DAY };
            let cold = self.names() + day * DAY - pending;
            let need = cut * cold.saturating_sub(self.b * self.arenas);
            let slack = (spare * self.b).checked_sub(need)?;
            let rules = init_limit.min(slack / net);
            let cap = ((rules + pending) / self.a).min(day * self.arenas);
            caps.push(cap);
        }
        Some(calendar::schedule(self.arenas, &caps))
    }

    pub fn report(self) -> Value {
        let variants = MENU.map(|t| {
            let short = self.plan(t, 7, RAM);
            let repeated = [14, 28, 56].map(|days| {
                self.plan(t, days, RAM).map(|p| {
                    let peak = p
                        .costs
                        .chunks(7)
                        .map(|w| w.iter().sum::<u128>())
                        .max()
                        .unwrap();
                    if let Some(s) = &short {
                        assert_eq!(p.costs[..7], s.costs);
                    }
                    json!({"days":days,"folds":p.total(),"sync":p.synchronous,
                        "peak_witness_week":peak,"average_week_floor":p.total().div_ceil(days/7)})
                })
            });
            json!({"tariff":t.name,"bits":t.bits,"literal":t.literal,"pin_bytes":t.pin,
                "initial":self.start(t),"zero_fold_week":self.start(t)+(t.bits*WEEK).div_ceil(8),
                "week":short.map(|p|p.report()),"repeated":repeated})
        });
        json!({"h":self.h,"ordinal":self.ordinal,"b":self.b,"arenas":self.arenas,
            "initial_per_arena":self.n,"extra_arenas":self.extra,"old":self.names(),
            "per_day":self.a,"base_pages":self.pages(0),"base_cuts":self.cuts(),
            "week_dense_pages":self.pages(7),"variants":variants,
            "weekly_publications":self.publications().report()})
    }
}
