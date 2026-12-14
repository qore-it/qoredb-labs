//! Additional service for temporal selection, colocated proofs and renewal.
use super::*;
use qoredb_goals::temporal::{KEYS, LAYOUTS, SHAPES, index, original};
use std::collections::BTreeMap;
#[path = "select_delta.rs"]
pub(crate) mod delta;
#[path = "weave.rs"]
pub(crate) mod weave;

const PROFILE: &[u8] = include_bytes!("../../../../../docs/research/select-plan.json");
const DOCUMENT: &[u8] = include_bytes!("../../../../../docs/research/select-cost.md");
const PLAN: &[u8] = include_bytes!("../../../../../docs/research/select-protocol.md");
const POINTS: [u128; 6] = [0, 10000, 50000, 100000, 250000, 1000000];
const MEMORY: [u128; 5] = [8, 32, 128, 512, 2048];
const PER_RUN: u128 = 576;
const DAY: u128 = 86400;

#[derive(Deserialize)]
struct Previous {
    pb: u64,
    slow: u64,
    replace: bool,
    churn: bool,
    pack: Pack,
}

#[derive(Clone, Deserialize)]
struct Files {
    anchor: usize,
    index: usize,
    replay: usize,
    auxiliary_pages: usize,
    longest: usize,
    sizes: Vec<usize>,
    occupancy: Vec<usize>,
    #[serde(skip)]
    compact_lookup: Option<usize>,
}

#[derive(Serialize)]
struct Directory {
    runs: u128,
    seal_bytes: u128,
    route_bytes: u128,
    aux_bytes: u128,
    full_resident: u128,
    fence_resident: u128,
    lookup: u128,
    query_memory: u128,
    policy_refresh: u128,
    miss_ppm: [Option<u128>; 5],
    adversarial: [Option<u128>; 5],
}

fn miss(files: &Files, runs: u128, remaining: u128) -> u128 {
    if files.compact_lookup.is_some() {
        return delta::miss(&files.sizes, runs, remaining);
    }
    let occ = &files.occupancy;
    if occ.is_empty() {
        return 0;
    }
    let mut pages = remaining / 4096;
    let mut hits = 0;
    let mut order = occ.to_vec();
    order.sort_unstable_by(|x, y| y.cmp(x));
    for n in order {
        let used = runs.min(pages);
        hits += used * n as u128;
        pages -= used;
    }
    let total = runs * KEYS as u128;
    ((total - hits) * ONE).div_ceil(total)
}

impl Directory {
    fn new(input: &Previous, files: &Files, layout: &str, entire: bool) -> Self {
        let runs = (u128::from(input.pb) * 10_000_000_000).div_ceil(PER_RUN);
        let levels = (runs - 1).ilog2() + 2;
        let header = files.anchor as u128;
        let seal_bytes = header + 64;
        let route_bytes = if files.compact_lookup.is_some() {
            files.sizes.iter().sum::<usize>() as u128
        } else {
            files.index as u128
        };
        let aux_bytes = files.auxiliary_pages as u128 * u128::from(input.pack.locator_width);
        let fence_resident = seal_bytes * runs;
        let full_resident = fence_resident + route_bytes * runs;
        let mut lookup = 16 * u128::from(levels) + 128 + 32 + 352;
        if layout != "Formula" {
            lookup += 16
                + if entire {
                    *files.sizes.iter().max().unwrap() as u128
                } else if let Some(n) = files.compact_lookup {
                    n as u128
                } else if layout == "Flat" {
                    32 + 6 * 48
                } else {
                    32 + 16 * u128::from(1 + files.longest.ilog2())
                };
        }
        let policy_refresh = (128 * runs).div_ceil(30 * DAY);
        let miss_ppm = MEMORY.map(|gb| {
            (gb * 1000 * ONE)
                .checked_sub(fence_resident)
                .map(|rem| miss(files, runs, rem))
        });
        Self {
            runs,
            seal_bytes,
            route_bytes,
            aux_bytes,
            full_resident,
            fence_resident,
            lookup,
            query_memory: (QUERY * lookup).div_ceil(4096),
            policy_refresh,
            miss_ppm,
            adversarial: miss_ppm.map(|x| x.map(|v| if v == 0 { 0 } else { ONE })),
        }
    }

    fn minimum(&self, files: &Files, ppm: u128) -> u128 {
        if files.occupancy.is_empty() {
            return self.fence_resident;
        }
        let unit = if files.compact_lookup.is_some() {
            1
        } else {
            4096
        };
        let (mut lo, mut hi) = (0, self.route_bytes * self.runs / unit);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if miss(files, self.runs, mid * unit) <= ppm {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        self.fence_resident + lo * unit
    }
}

impl Previous {
    fn policy(&self) -> Policy {
        Policy {
            layout: LayoutPrice {
                authority: "Log",
                siblings: 8,
                retire: false,
            },
            replace: self.replace,
            churn: self.churn,
            raw: 1000000,
            pb: self.pb,
            slow: self.slow,
        }
    }
    fn check(&self, prior: &Value, grid: &Grid) -> Result<()> {
        let p = &self.pack;
        let z = self.policy();
        let width = 5120u64.next_multiple_of(p.unit);
        if p.data_records != 25
            || p.data_width != width
            || p.allocated != 25 * width
            || p.locator_width != 4160u64.next_multiple_of(p.unit)
            || p.memory_bps != 6250000
            || p.units != (25 * width * 4096).div_ceil(4160) + 577
            || p.read_increment != query(width) - BASE_Q
        {
            return Err("wrong prior material".into());
        }
        let placeholder = Row {
            family: "One".into(),
            name: String::new(),
            kind: "Bundle".into(),
            width,
            records: 25,
            locator_records: 0,
            catalog_bytes: 576,
            views: vec![],
        };
        let regenerated = deploy(grid, &placeholder, p, z)?;
        for key in [
            "masks",
            "groups",
            "limits",
            "case190_hit",
            "case190_miss",
            "bills_sha256",
        ] {
            if prior[key] != regenerated[key] {
                return Err(format!("Canopy mismatch: {key}").into());
            }
        }
        Ok(())
    }
}

fn quote(grid: &Grid, old: &Previous, d: &Directory, i: usize) -> Result<Case> {
    let input = grid.get(&(old.pb, old.slow, i)).ok_or("wrong calendar")?;
    let z = old.policy();
    let prior = Star::new(
        &frontier::stats(1024, Shape::Shift),
        Shape::Shift,
        z.layout,
        z.raw,
    )
    .frame(z.raw, input.bulk);
    let m = u128::from(input.bulk);
    let mut change = z.adjust(&old.pack, input.bulk, prior.bodies);
    let extra = (d.seal_bytes - 64) + (d.aux_bytes * 4096).div_ceil(4160);
    change.body += u64::try_from((m * extra).div_ceil(PER_RUN))?;
    let cold = lifetime::bill(&input.calendar, old.slow, change.body);
    let pb = u128::from(old.pb);
    let mut oracle = prior.check(&cold, pb, old.slow, true);
    let hz = 100 * m;
    let add = 32 * hz;
    let denominator = if old.churn { 1 } else { PER_RUN };
    let build = (hz * (d.seal_bytes - 64 + d.aux_bytes)).div_ceil(denominator);
    let replay = (hz * 20480).div_ceil(denominator);
    let refresh = d.policy_refresh;
    let repair = add.div_ceil(7);
    let audit = add.div_ceil(30);
    oracle.stored += 4 * add * DAY;
    oracle.read += 3 * add + repair + 4 * audit + add + refresh + replay;
    oracle.write += 2 * add + repair + 2 * (refresh + build);
    oracle.source += 2 * add + repair.div_ceil(2) + audit + refresh + replay;
    oracle.target += add + repair + refresh + build;
    oracle.link[0] += repair.div_ceil(2);
    oracle.ingress += repair;
    oracle.restore += repair;
    oracle.fits &= oracle.link[0] <= pb * 800 * ONE && oracle.ingress <= pb * 1800 * ONE;
    Ok(Case {
        adjusted: change,
        oracle,
        memory: old.pack.memory_bps + d.query_memory,
        pb,
    })
}

fn group(
    grid: &Grid,
    old: &Previous,
    shape: &str,
    layout: &str,
    files: &Files,
    entire: bool,
) -> Result<Value> {
    let d = Directory::new(old, files, layout, entire);
    let p = &old.pack;
    let mut caps = vec![];
    let mut fixed = [0u64; 6];
    let mut extra = [0u64; 4];
    let mut receipts = vec![];
    let mut partial = [0u64; 5];
    let mut adverse = [0u64; 5];
    let has_index = layout != "Formula";
    for i in 0..48 {
        let case = quote(grid, old, &d, i)?;
        let limit = case.limit(p)?;
        caps.push(limit);
        for (j, ppm) in POINTS.into_iter().enumerate() {
            if limit.is_some_and(|v| v >= ppm) {
                fixed[j] |= 1 << i;
            }
        }
        let data_page = query(p.data_width);
        let aux = query(p.locator_width);
        let probe = |inc| case.price(p.read_increment + inc).fits;
        for (j, surcharge) in [
            u128::from(has_index) * aux,
            (1 + u128::from(has_index)) * aux,
            data_page,
            aux,
        ]
        .into_iter()
        .enumerate()
        {
            if probe(surcharge) {
                extra[j] |= 1 << i;
            }
        }
        for j in 0..MEMORY.len() {
            if let Some(v) = limit {
                if d.miss_ppm[j].is_some_and(|m| m <= v) {
                    partial[j] |= 1 << i;
                }
                if d.adversarial[j].is_some_and(|m| m <= v) {
                    adverse[j] |= 1 << i;
                }
            }
        }
        receipts.push(case);
    }
    let cap = caps.iter().copied().min().flatten();
    let last = &receipts[47];
    Ok(
        json!({"shape":shape,"layout":layout,"pb":old.pb,"slow":old.slow,"replace":old.replace,
        "churn":old.churn,"allocation":p.unit,"whole_entry":entire,"directory":d,"ceilings":caps,
        "all_limit":cap,"minimum":cap.map(|limit|d.minimum(files,limit)),
        "fixed":fixed,"extra":extra,"cache":partial,"adversarial":adverse,
        "pass":fixed.map(u64::count_ones),"under_cap":partial.map(u64::count_ones),
        "stress":extra.map(u64::count_ones),"billing_sha256":digest_of(&receipts)?,
        "case190":last.price(p.read_increment),"miss190":last.price(p.charge(ONE,false,false))}),
    )
}

fn inputs(dir: &Path) -> Result<(Value, Grid)> {
    let spec: Value = serde_json::from_slice(PROFILE)?;
    let inputs = fs::read(dir.join("canopy-price.out"))?;
    if spec["price_sha256"] != sha256_hex(&inputs)
        || spec["resident_gb"] != json!(MEMORY)
        || spec["metadata_miss_ppm"] != json!(POINTS)
    {
        return Err("invalid selection price source".into());
    }
    let edge: Value = serde_json::from_slice(&inputs)?;
    let edge_bytes = fs::read(dir.join("edge.json"))?;
    let prior: Value = serde_json::from_slice(&edge_bytes)?;
    if sha256_hex(&edge_bytes) != spec["edge_sha256"]
        || prior["roots"]["canopy-price"] != spec["price_sha256"]
        || prior["input"]["profile"]["mix_sha256"] != spec["mix_sha256"]
    {
        return Err("unbound price".into());
    }
    let grid = read(dir, &prior["input"]["profile"])?;
    Ok((edge, grid))
}

pub(crate) fn run(dir: &Path) -> Result<Value> {
    let (edge, grid) = inputs(dir)?;
    let bytes = fs::read(dir.join("physical.out"))?;
    let observed: Value = serde_json::from_slice(&bytes)?;
    let audit: Value = serde_json::from_slice(&fs::read(dir.join("verify.out"))?)?;
    if audit["ok"] != true
        || audit["sha256"] != sha256_hex(&bytes)
        || observed["plan_sha256"] != sha256_hex(PROFILE)
    {
        return Err("unverified temporal prices".into());
    }
    let mut plans = BTreeMap::new();
    for shape in SHAPES {
        let facts = original(shape);
        for layout in LAYOUTS {
            if layout == "Formula" && shape != "Clock" {
                continue;
            }
            let f = observed["rows"]
                .as_array()
                .ok_or("missing study")?
                .iter()
                .find(|r| r["shape"] == shape && r["layout"] == layout)
                .ok_or("missing physical directory")?;
            let table = index::make(shape, layout, &facts)?;
            let measured: Files = serde_json::from_value(f["files"].clone())?;
            if measured.index != table.bytes.len()
                || measured.replay != 20480
                || measured.sizes != table.sizes
                || measured.longest != table.longest
                || measured.occupancy != table.occupancy
                || measured.auxiliary_pages * 4096 != measured.replay + measured.index
                || measured.anchor != 128 + table.pointers.len() + 32 * measured.auxiliary_pages
            {
                return Err("wrong directory cost".into());
            }
            plans.insert((shape, layout), measured);
        }
    }
    let mut rows = vec![];
    for previous in edge["rows"]
        .as_array()
        .ok_or("no prices")?
        .iter()
        .filter(|r| r["canopy"]["depth"] == 6)
    {
        let old: Previous = serde_json::from_value(previous.clone())?;
        old.check(previous, &grid)?;
        for (&(shape, layout), files) in &plans {
            for entire in [false, true] {
                rows.push(group(&grid, &old, shape, layout, files, entire)?);
            }
        }
    }
    if rows.len() != 1216 {
        return Err("wrong select deployment count".into());
    }
    Ok(
        json!({"schema":"qoredb-select/price/v1","plan_sha256":sha256_hex(PROFILE),
        "protocol_sha256":sha256_hex(PLAN),"cost_sha256":sha256_hex(DOCUMENT),"physical_sha256":sha256_hex(&bytes),
        "qualification_evidence":false,"prior_bills":32*48,"miss_ppm":POINTS,"gb":MEMORY,
        "stress":["cold_route","cold_route_and_fence","other_data_record","feed_page"],"rows":rows}),
    )
}
