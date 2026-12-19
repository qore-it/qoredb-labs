use super::*;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Limits {
    pub pool: u128,
    pub source: u128,
    pub link: u128,
    pub slow: u128,
    pub ingress: u128,
    pub target: u128,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Bill {
    pub fast_link: u128,
    pub slow_link: u128,
    pub ingress: u128,
    pub target: u128,
    pub pool: u128,
    pub source: u128,
    pub shared_read: u128,
    pub donors: u128,
}

/// Uniform, Known, Surprise, Rotate, Withdraw. Demand denominator is 56.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Fit {
    pub covered: u8,
    pub search: u128,
    pub pool: u128,
    pub source: u128,
    pub failed: u8,
    pub min_ppm: u128,
    pub max_qps: Option<u128>,
}
impl Fit {
    pub fn fits(&self) -> bool {
        self.failed == 0
    }
}

impl Plan {
    fn limits(&self, s: Scenario, ppm: u128) -> Limits {
        let cap = |bps: u128| bps * s.pb * (100 - self.reserve_pct) * ppm / (100 * M);
        let link = cap(self.link_bps_pb);
        Limits {
            pool: cap(self.pool_bps_pb),
            source: cap(self.source_bps_pb),
            link,
            slow: link * s.helper_pct / 100,
            ingress: cap(self.ingress_bps_pb),
            target: cap(self.target_bps_pb),
        }
    }

    pub(crate) fn price(&self, scenario: Scenario, design: Design) -> Row {
        let card = self.ledger(scenario, design);
        let placement = scenario.placement;
        let a = placement.divisor();
        let donors = if placement == Placement::Array8 { 3 } else { a };
        let raw_floor = (scenario.pb
            * PB
            * (placement.sites() * self.repair_seconds + (1 + donors) * self.audit_seconds))
            .div_ceil(a * self.repair_seconds * self.audit_seconds);
        let limits = self.limits(scenario, M);
        let test = Test {
            p: self,
            s: scenario,
            d: design,
            c: &card,
        };
        let bill = test.bill(limits, false);
        let cold = std::array::from_fn(|i| test.fit(i, card.point_cold));
        let cached = std::array::from_fn(|i| test.fit(i, card.point_cached));
        Row {
            scenario,
            design,
            raw_floor,
            limits,
            card,
            bill,
            cold,
            cached,
        }
    }
}

struct Test<'a> {
    p: &'a Plan,
    s: Scenario,
    d: Design,
    c: &'a Card,
}

impl Test<'_> {
    fn bill(&self, lim: Limits, rotate: bool) -> Bill {
        let c = self.c;
        let tier = self.s.placement;
        let donors = tier.donors();
        let h = c.hot_repair.div_ceil(2);
        let r = c.cold_repair;
        let (fast_link, slow_link, ingress) = match tier {
            Placement::Three => {
                let slow = (r / 2).min(lim.slow.saturating_sub(h));
                (h + r - slow, h + slow, 2 * h + r)
            }
            Placement::Pair4 => (h + r, h + r, 2 * (h + r)),
            Placement::Array8 => {
                let x = r.div_ceil(2).min(lim.slow);
                let fast = x.max(r - x);
                (h + fast, x, 5 * fast + x + 2 * h)
            }
        };
        let target = c.repair + c.stream + c.archive;
        let rebuild = if self.d.architecture == Architecture::Side {
            self.p.payload_bps
        } else {
            0
        };
        let (read, write) = if rotate {
            (c.rotate_read, c.rotate_write)
        } else {
            (0, 0)
        };
        let shared_read = c.stream + 4 * c.flow.base + rebuild + c.rewrite + 2 * c.abandoned + read;
        let pool = 6 * c.stream
            + tier.sites() * c.archive
            + shared_read
            + 2 * c.abandoned
            + c.rewrite
            + write
            + c.audit
            + ingress
            + c.repair;
        let source = fast_link
            + c.stream
            + c.hot_bytes.div_ceil(self.p.audit_seconds)
            + c.share_bytes.div_ceil(self.p.audit_seconds);
        Bill {
            fast_link,
            slow_link,
            ingress,
            target,
            pool,
            source,
            shared_read,
            donors,
        }
    }

    fn fit(&self, index: usize, point: u128) -> Fit {
        let k = self.d.indexed;
        let known = if k == 0 { 0 } else { 48 + k };
        let covered = match index {
            0 => 7 * k,
            1 | 3 => known,
            2 => {
                if k == 8 {
                    56
                } else {
                    k
                }
            }
            _ => {
                if self.d.terms == Terms::Borrow {
                    0
                } else {
                    known
                }
            }
        };
        let weight = u128::from(covered);
        let cost = weight * self.c.ranked + (56 - weight) * self.c.scan;
        let search = (self.p.search_qps * cost).div_ceil(56);
        let other = point + self.c.range;
        let rotate = index == 3;
        let test = |ppm| {
            let limits = self.p.limits(self.s, ppm);
            let base = self.bill(limits, rotate);
            let queries = other + search;
            let pool = base.pool + queries;
            let source = base.source + (base.shared_read + queries).div_ceil(base.donors);
            let failed = u8::from(pool > limits.pool)
                | (u8::from(source > limits.source) << 1)
                | (u8::from(base.fast_link > limits.link) << 2)
                | (u8::from(base.slow_link > limits.slow) << 3)
                | (u8::from(base.ingress > limits.ingress) << 4)
                | (u8::from(base.target > limits.target) << 5);
            (failed, pool, source)
        };
        let (failed, pool, source) = test(M);
        let base = self.bill(self.p.limits(self.s, M), rotate);
        let limits = self.p.limits(self.s, M);
        let room = limits.pool.checked_sub(base.pool + other).zip(
            limits
                .source
                .checked_sub(base.source)
                .and_then(|room| (room * base.donors).checked_sub(base.shared_read + other)),
        );
        let max_qps = room
            .filter(|_| failed & !3 == 0)
            .map(|(a, b)| 56 * a.min(b) / cost);
        // Rebalance donors at every candidate price, not just at the nominal link.
        let mut hi = M;
        while test(hi).0 != 0 {
            hi *= 2;
        }
        let mut lo = 0;
        while lo + 1 < hi {
            let mid = (lo + hi) / 2;
            if test(mid).0 == 0 {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        Fit {
            covered,
            search,
            pool,
            source,
            failed,
            min_ppm: hi,
            max_qps,
        }
    }
}
