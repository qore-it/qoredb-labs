//! Per-tier requests. Streams allow one short final request per week.
use super::{
    cost::rate,
    ledger::Params,
    planes::{Code, UNIT, scaled},
};
use serde_json::{Value, json};

pub const SECONDS: u128 = 604_800;
const MIB: u128 = 1 << 20;

#[derive(Default, Clone, Copy)]
struct Direction {
    bandwidth: u128,
    requests: u128,
}
impl Direction {
    fn stream(&mut self, bps: u128, max: u128) {
        self.bandwidth += bps;
        self.requests += (bps * SECONDS).div_ceil(UNIT * max);
    }
    fn random(&mut self, requests: u128, width: u128) {
        self.bandwidth += scaled(requests * width, SECONDS);
        self.requests += requests;
    }
    fn report(self) -> Value {
        json!({"bps":rate(self.bandwidth),"weekly_bytes":(self.bandwidth*SECONDS).div_ceil(UNIT),
            "weekly_requests":self.requests,"rps":self.requests.div_ceil(SECONDS)})
    }
}

#[derive(Clone, Copy)]
pub struct Tier {
    read: Direction,
    write: Direction,
    retained: u128,
    replacement: u128,
    max: u128,
}

impl Tier {
    pub fn new(max: u128) -> Self {
        Self {
            read: Direction::default(),
            write: Direction::default(),
            retained: 0,
            replacement: 0,
            max,
        }
    }
    pub fn read(&mut self, v: u128) {
        self.read.stream(v, self.max);
    }
    pub fn write(&mut self, v: u128) {
        self.write.stream(v, self.max);
    }
    pub fn frames(&mut self, frames: u128, bytes: u128) {
        self.write.bandwidth += scaled(frames * bytes, SECONDS);
        self.write.requests += frames * bytes.div_ceil(self.max);
    }
    pub fn gets(&mut self, requests: u128, width: u128) {
        self.read.random(requests, width);
    }
    pub fn puts(&mut self, requests: u128, width: u128) {
        self.write.random(requests, width);
    }
    pub fn stock(&mut self, bytes: u128, overlap: u128) {
        self.retained += bytes;
        self.replacement += overlap;
    }
    pub fn rate(self) -> u128 {
        self.read.bandwidth + self.write.bandwidth
    }
    pub fn calls(self) -> u128 {
        self.read.requests + self.write.requests
    }
    pub fn report(self) -> Value {
        let size = (self.retained + self.replacement) * 5;
        json!({"read":self.read.report(),"write":self.write.report(),"bps":rate(self.rate()),
            "steady_bytes":self.retained.div_ceil(UNIT),"overlap_bytes":self.replacement.div_ceil(UNIT),
            "capacity_with_reserve":size.div_ceil(4*UNIT),"stream_unit":self.max,
            "required_bps_before_reserve":(self.rate()*5).div_ceil(4*UNIT),
            "required_rps_before_reserve":(self.calls()*5).div_ceil(4*SECONDS)})
    }

    // A sizing example, not a storage quote or a promised service.
    pub fn lanes(self, ops: u128, mib: u128) -> Value {
        let by_ops = (self.calls() * 5).div_ceil(4 * ops * SECONDS);
        let by_bandwidth = (self.rate() * 5).div_ceil(4 * mib * MIB * UNIT);
        let required = by_ops.max(by_bandwidth);
        let fits = |n| {
            n * 4 * ops * SECONDS >= self.calls() * 5 && n * 4 * mib * MIB * UNIT >= self.rate() * 5
        };
        assert!(fits(required) && !fits(required - 1));
        json!({"iops_per_lane":ops,"mib_per_second_per_lane":mib,
            "by_iops":by_ops,"by_bandwidth":by_bandwidth,"required":required})
    }

    // n3 and fresh3 are three times the logical bytes (the selector
    // term is fractional). Do not round the individual coded streams.
    pub fn custody(&mut self, params: &Params, code: Code, class: usize, n3: u128, fresh3: u128) {
        let before = self.rate();
        let old = n3 * code.copies;
        let target = old / 16;
        assert_eq!(old % 16, 0);
        self.stock(old / 3, target / 3);
        let audit = old / (3 * params.audit_seconds);
        let source = n3 * code.source[class] / (3 * params.repair_seconds);
        let replace = target / (3 * params.repair_seconds);
        let growth = fresh3 * code.copies / (3 * SECONDS);
        self.read(audit);
        self.read(source);
        self.write(replace);
        self.read(replace);
        self.write(growth);
        self.read(growth);
        assert_eq!(
            3 * (self.rate() - before),
            code.retained(params, n3)[class] + code.output(fresh3)
        );
    }
}
