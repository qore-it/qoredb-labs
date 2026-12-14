//! Price the physical records over the identical calendar, not an average star.
#[path = "canopy.rs"]
pub(super) mod canopy;
#[path = "select.rs"]
pub(super) mod select;
use crate::{
    Grid, LayoutPrice, Result, Shape, Star, frontier,
    lifetime::{self, Cost},
    produce, read,
};
use qoredb_goals::canonical::{digest_of, sha256_hex};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, path::Path};

const SPEC: &[u8] = include_bytes!("../../../../../docs/research/edge-plan.json");
const EXT: &[u8] = include_bytes!("../../../../../docs/research/edge-direct.md");
const NOTE: &[u8] = include_bytes!("../../../../../docs/research/edge-cost.md");
const PROTOCOL: &[u8] = include_bytes!("../../../../../docs/research/edge-protocol.md");
const ONE: u128 = 1_000_000;
const QUERY: u128 = 200 * ONE;
const BASE_Q: u128 = 457_812_500;
const MISSES: [u128; 5] = [0, 100000, 250000, 500000, 1000000];

#[derive(Deserialize)]
struct View {
    view: usize,
    index_len: u64,
    index_start: u64,
    cold_records: u64,
}
#[derive(Deserialize)]
struct Row {
    family: String,
    name: String,
    kind: String,
    width: u64,
    records: u64,
    locator_records: u64,
    catalog_bytes: u64,
    views: Vec<View>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Pack {
    unit: u64,
    isolated: bool,
    data_width: u64,
    locator_width: u64,
    data_records: u64,
    locator_records: u64,
    allocated: u64,
    units: u64,
    tickets: u64,
    metadata_bytes: u64,
    locator_accesses: u64,
    max_accesses: u64,
    read_increment: u128,
    memory_bps: u128,
}

fn query(bytes: u64) -> u128 {
    (QUERY * (64 + 9 * u128::from(bytes))).div_ceil(4 * 4096)
}

impl Pack {
    fn direct(mut self, standalone_catalog: bool) -> Self {
        if !standalone_catalog {
            self.locator_records = 0;
            self.allocated = self.data_records * self.data_width;
            self.units = (self.allocated * 4096).div_ceil(4160) + 576;
        }
        self.tickets = 0;
        self.metadata_bytes = 8 * 64;
        self.memory_bps = (QUERY * 64).div_ceil(4096);
        self
    }

    fn from(row: &Row, unit: u64, isolated: bool) -> Result<Self> {
        let slots = if isolated { 80 } else { 1 };
        let data_width = row.width.next_multiple_of(unit);
        let locator_width = 4160u64.next_multiple_of(unit);
        let data_records = row.records.next_multiple_of(slots);
        let locator_records = row.locator_records.next_multiple_of(slots);
        let allocated = data_width * data_records + locator_width * locator_records;
        let units = (allocated * 4096).div_ceil(4160) + row.catalog_bytes;
        if row.views.len() != 9
            || row.catalog_bytes != 576
            || !(4160..=8192).contains(&row.width)
            || !row.records.is_multiple_of(25)
            || row.records == 0
            || row.records > 225
            || row.locator_records > 450
        {
            return Err("unexpected record or directory geometry".into());
        }
        let (mut tickets, mut metadata_bytes, mut locator_accesses, mut max_accesses) =
            (0, 0, 0, 0);
        for (i, v) in row.views.iter().enumerate() {
            if i != v.view
                || v.index_start >= row.locator_records * 4096
                || v.index_len == 0
                || v.index_len > 200000
            {
                return Err("invalid view directory".into());
            }
            let end = (v.index_start + v.index_len).div_ceil(4096);
            if end > row.locator_records || end - v.index_start / 4096 != v.cold_records {
                return Err("unpaid cold directory fetch".into());
            }
            tickets += v.index_len;
            if i > 0 {
                metadata_bytes += 64 + v.index_len;
                locator_accesses += v.cold_records;
                max_accesses = max_accesses.max(v.cold_records);
            }
        }
        let memory_bps = (QUERY * u128::from(metadata_bytes)).div_ceil(8 * 4096);
        Ok(Self {
            unit,
            isolated,
            data_width,
            locator_width,
            data_records,
            locator_records,
            allocated,
            units,
            tickets,
            metadata_bytes,
            locator_accesses,
            max_accesses,
            read_increment: query(data_width) - BASE_Q,
            memory_bps,
        })
    }
    fn charge(&self, ppm: u128, extra: bool, worst: bool) -> u128 {
        let a = if worst {
            8 * self.max_accesses
        } else {
            self.locator_accesses
        };
        self.read_increment
            + (query(self.locator_width) * u128::from(a) * ppm).div_ceil(8 * ONE)
            + if extra { query(self.locator_width) } else { 0 }
    }
}

#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
struct Change {
    bulk: u64,
    body: u64,
    verification: u128,
    temporary_write_per_owner: u128,
}

#[derive(Clone, Copy)]
struct Policy {
    layout: LayoutPrice,
    replace: bool,
    churn: bool,
    raw: u64,
    pb: u64,
    slow: u64,
}

impl Policy {
    fn adjust(self, p: &Pack, bulk: u64, old: [u64; 2]) -> Change {
        let copies = if self.layout.authority == "Image" || self.layout.retire {
            9
        } else {
            1
        };
        let credit = if self.replace {
            copies * (self.raw / 10)
        } else {
            0
        };
        let body = old[usize::from(self.replace)] + (bulk * (p.units - credit)).div_ceil(9);
        let hz = u128::from(bulk) * 100;
        let div = if self.churn { 1 } else { 9 };
        let fused = if p.tickets == 0 { 576 } else { 0 };
        let verification = (hz * (900000 + u128::from(p.tickets + fused))).div_ceil(div);
        let temporary_write_per_owner = (hz * u128::from(p.allocated + fused)).div_ceil(div);
        Change {
            bulk,
            body,
            verification,
            temporary_write_per_owner,
        }
    }
}

#[derive(Clone, Copy, Serialize)]
struct Case {
    adjusted: Change,
    oracle: Cost,
    memory: u128,
    pb: u128,
}

impl Case {
    fn price(&self, physical: u128) -> Cost {
        let c = self.adjusted;
        let mut cell = self.oracle;
        cell.read += physical + self.memory + c.verification;
        cell.write += 2 * c.temporary_write_per_owner;
        cell.source += physical.div_ceil(6) + self.memory + c.verification;
        cell.target += c.temporary_write_per_owner;
        cell.query += physical + self.memory;
        cell.fits &= cell.read + cell.write <= self.pb * 4000 * ONE
            && cell.source <= self.pb * 1280 * ONE
            && cell.target <= self.pb * 1920 * ONE;
        cell
    }
    fn limit(&self, p: &Pack) -> Result<Option<u128>> {
        let fits = |ppm| self.price(p.charge(ppm, false, false)).fits;
        if !fits(0) {
            return Ok(None);
        }
        let (mut a, mut b) = (0, ONE + 1);
        while b - a > 1 {
            let m = (a + b) / 2;
            if fits(m) {
                a = m;
            } else {
                b = m;
            }
        }
        // Independent inversion: an extra byte costs one pool byte and 1/6 helper.
        let start = self.price(p.read_increment);
        let room = (self.pb * 4000 * ONE - start.read - start.write).min(
            (self.pb * 1280 * ONE - start.source) * 6 + 6 * p.read_increment.div_ceil(6)
                - p.read_increment,
        );
        let bound =
            (room * 8 * ONE / (query(p.locator_width) * u128::from(p.locator_accesses))).min(ONE);
        if !fits(a) || (a < ONE && fits(a + 1)) || a != bound {
            return Err("incorrect cache limit".into());
        }
        Ok(Some(a))
    }
}

fn deploy(grid: &Grid, row: &Row, p: &Pack, z: Policy) -> Result<Value> {
    let s = frontier::stats(1024, Shape::Shift);
    let star = Star::new(&s, Shape::Shift, z.layout, z.raw);
    let mut limits = vec![];
    let mut masks = [0u64; 7];
    let mut groups = vec![];
    let mut bills = vec![];
    for i in 0..48 {
        let input = grid.get(&(z.pb, z.slow, i)).ok_or("missing price key")?;
        let prior = star.frame(z.raw, input.bulk);
        let adjusted = z.adjust(p, input.bulk, prior.bodies);
        let original = lifetime::bill(&input.calendar, z.slow, adjusted.body);
        let case = Case {
            adjusted,
            oracle: prior.check(&original, z.pb.into(), z.slow, true),
            memory: p.memory_bps,
            pb: z.pb.into(),
        };
        if i % 16 == 0 {
            groups.push(adjusted);
        }
        if adjusted != groups[i / 16] {
            return Err("wrong price group".into());
        }
        let limit = case.limit(p)?;
        for (j, ppm) in MISSES.into_iter().enumerate() {
            if limit.is_some_and(|l| l >= ppm) {
                masks[j] |= 1 << i;
            }
        }
        if case.price(p.charge(ONE, true, false)).fits {
            masks[5] |= 1 << i;
        }
        if case.price(p.charge(ONE, false, true)).fits {
            masks[6] |= 1 << i;
        }
        limits.push(limit);
        bills.push(case);
    }
    let last = &bills[47];
    let all = limits.iter().copied().min().flatten();
    let stars = (u128::from(z.pb) * 1_000_000_000_000_000).div_ceil(900000);
    Ok(
        json!({"layout":z.layout.authority,"detach":z.layout.retire,"kind":row.kind,"placement":row.name,
        "pb":z.pb,"slow":z.slow,"scenario":if z.raw==1000000{"Raw"}else{"Blend"},
        "replace":z.replace,"churn":z.churn,"pack":p,"groups":groups,"limits":limits,
        "all_limit":all,"masks":masks,"pass":masks.map(u64::count_ones),
        "case190_hit":last.price(p.read_increment),"case190_miss":last.price(p.charge(ONE,false,false)),
        "resident_bytes":stars*(u128::from(p.tickets)+576),"temporary_bytes":2*(p.allocated+if p.tickets==0{576}else{0}),
        "bills_sha256":digest_of(&bills)?}),
    )
}

fn push(
    grid: &Grid,
    r: &Row,
    p: Pack,
    z: Policy,
    direct: bool,
    rows: &mut Vec<Value>,
) -> Result<()> {
    if !direct {
        rows.push(deploy(grid, r, &p, z)?);
        return Ok(());
    }
    for standalone in [false, true] {
        let mut output = deploy(grid, r, &p.direct(standalone), z)?;
        let versions = z.pb * 10000000000;
        output["standalone_catalog"] = json!(standalone);
        output["minimum_hot_bytes"] = json!(
            output["all_limit"]
                .as_u64()
                .map(|ppm| (versions * (1000000 - ppm)).div_ceil(1000000) * 64)
        );
        rows.push(output);
    }
    Ok(())
}

pub(super) fn run(dir: &Path, direct: bool) -> Result<Value> {
    let spec: Value = serde_json::from_slice(SPEC)?;
    let splice: Value = serde_json::from_slice(crate::SPEC)?;
    let old = fs::read(dir.join("cost.out"))?;
    if spec["cost_sha256"] != sha256_hex(&old)
        || old != format!("{}\n", produce(dir)?).as_bytes()
        || spec["cold_miss_ppm"] != json!(MISSES)
        || query(4160) != BASE_Q
    {
        return Err("old star or rate not reproduced".into());
    }
    let grid = read(dir, &splice)?;
    let bytes = fs::read(dir.join("physical.out"))?;
    let mut physical: Value = serde_json::from_slice(&bytes)?;
    let checked: Value = serde_json::from_slice(&fs::read(dir.join("verified.out"))?)?;
    if checked["ok"] != true
        || checked["sha256"] != sha256_hex(&bytes)
        || physical["plan_sha256"] != sha256_hex(SPEC)
        || physical["protocol_sha256"] != sha256_hex(PROTOCOL)
    {
        return Err("unverified page reads".into());
    }
    let all: Vec<Row> = serde_json::from_value(physical["rows"].take())?;
    let diagnostic = if direct {
        let extension = fs::read(dir.join("direct.out"))?;
        let result: Value = serde_json::from_slice(&extension)?;
        let audit: Value = serde_json::from_slice(&fs::read(dir.join("audit-direct.out"))?)?;
        if audit["ok"] != true
            || audit["sha256"] != sha256_hex(&extension)
            || result["extension_sha256"] != sha256_hex(EXT)
            || result["plan_sha256"] != sha256_hex(SPEC)
            || !std::str::from_utf8(EXT)?.contains(&sha256_hex(&fs::read(dir.join("price.out"))?))
        {
            return Err("unbound direct comparison".into());
        }
        Some(sha256_hex(&extension))
    } else {
        None
    };
    let mut rows = vec![];
    for authority in ["Log", "Tree", "Image"] {
        for retire in [false, true] {
            if authority == "Image" && retire {
                continue;
            }
            let independent = authority == "Image" || retire;
            let layout = LayoutPrice {
                authority,
                retire,
                siblings: 8,
            };
            for placement in all
                .iter()
                .filter(|r| r.family == "One" && r.kind.starts_with("Image") == independent)
            {
                if direct && !placement.kind.ends_with("Bundle") {
                    continue;
                }
                for unit in [1, 512, 4096] {
                    for isolated in [false, true] {
                        let p = Pack::from(placement, unit, isolated)?;
                        for churn in [false, true] {
                            for replace in [false, true] {
                                for raw in [1000000, 625000] {
                                    for pb in [2, 10] {
                                        for slow in [100, 25] {
                                            push(
                                                &grid,
                                                placement,
                                                p,
                                                Policy {
                                                    layout,
                                                    replace,
                                                    churn,
                                                    raw,
                                                    pb,
                                                    slow,
                                                },
                                                direct,
                                                &mut rows,
                                            )?;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if direct {
        if rows.len() != 7680 {
            return Err("missing direct variants".into());
        }
        return Ok(
            json!({"schema":"qoredb-edge/direct-cost/v1","qualification_evidence":false,
            "plan_sha256":sha256_hex(SPEC),"extension_sha256":sha256_hex(EXT),"direct_sha256":diagnostic,
            "miss_ppm":MISSES,"additional":["another_index_level","worst_child_cold"],"rows":rows}),
        );
    }
    if rows.len() != 5760 {
        return Err("missing Edge variants".into());
    }
    Ok(
        json!({"schema":"qoredb-edge/cost/v1","plan_sha256":sha256_hex(SPEC),"cost_sha256":sha256_hex(NOTE),
        "qualification_evidence":false,"prior_sha256":sha256_hex(&old),"physical_sha256":sha256_hex(&bytes),
        "miss_ppm":MISSES,"additional":["catalog_cold","worst_child_cold"],"rows":rows}),
    )
}
