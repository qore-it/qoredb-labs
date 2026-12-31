//! Per-tier requests. Streams allow one short final request per week.
use super::{
    cost::rate,
    ledger::{self, Params},
    planes::{Code, Fixed, TRIANGLES, UNIT, scaled},
};
use serde_json::{Value, json};

pub const SECONDS: u128 = 604_800;
const MIB: u128 = 1 << 20;

// The same fixed point assignment, ordered log and home service in both
// screens. Membership, cache and incremental requests are accounted separately.
pub fn common(
    p: &Params,
    f: &Fixed,
    class: usize,
    selector_lost: bool,
    random_block: u128,
    object_size: u128,
) -> (Tier, Tier, Tier) {
    let pb = f.report["pb"].as_u64().unwrap() as u128;
    let frames = p.old_frames(pb);
    let (mut nvme, mut block, mut object) = (
        Tier::new(MIB / 4),
        Tier::new(MIB / 4),
        Tier::new(object_size),
    );
    let (tape, point) = (Code::new(TRIANGLES + 10), Code::new(30));
    let selected = ledger::mask_has(30, class as u8);
    let sel = if selected && selector_lost { 3 } else { 1 };
    let halves = if selected && !selector_lost { 4 } else { 2 };
    let points = ledger::POINT_ANSWERS * SECONDS;
    let arrivals = ledger::RECEIPT_CHECKS * SECONDS;
    nvme.gets(arrivals, 64);
    nvme.write(200 * ledger::SMALL * 250 * UNIT);
    nvme.stock(
        (200 * ledger::SMALL * 250 + ledger::RECEIPT_CHECKS * 64) * UNIT,
        0,
    );
    block.frames(4 * 100 * SECONDS, p.g / 100);
    block.read(2 * p.g * UNIT);
    object.read(4 * p.g * UNIT);
    object.read(p.relocation(pb) * UNIT);
    object.write(p.relocation(pb) * UNIT);
    object.read(3 * p.range_bps * UNIT);
    block.read(p.g * UNIT);
    block.read(scaled(4 * p.h, p.audit_seconds));
    block.read(scaled(2 * p.h, SECONDS));
    block.write(scaled(p.h, SECONDS));
    block.stock(4 * p.h * UNIT, p.h * UNIT);
    let width = if random_block == 0 {
        512
    } else {
        512u128.div_ceil(random_block) * random_block
    };
    block.gets(sel * points, width);
    block.gets(points, width);
    let clock = frames * 901 / 24 * 512;
    block.stock(clock * UNIT, 0);
    block.read(scaled(clock, p.audit_seconds));
    object.gets(points * halves, 512);
    let x = ledger::P1 / ledger::PPM;
    block.custody(p, point, class, frames * x, 100 * SECONDS * x);
    object.custody(
        p,
        point,
        class,
        3 * frames * ledger::X0,
        300 * SECONDS * ledger::X0,
    );
    object.custody(p, tape, class, 3 * f.n * 96, 3 * arrivals * 96);
    (nvme, block, object)
}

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
        if bytes > 0 {
            self.puts(frames, bytes);
            self.write.requests += frames * ((bytes - 1) / self.max);
        }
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
