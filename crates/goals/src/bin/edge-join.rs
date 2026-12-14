//! Join the same placement and arrival IDs, retaining each family of client clocks.
use qoredb_goals::canonical::{digest_of, sha256_hex};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    error::Error,
    fs,
    path::Path,
};

const SPEC: &[u8] = include_bytes!("../../../../docs/research/edge-plan.json");
const DIRECT: &[u8] = include_bytes!("../../../../docs/research/edge-direct.md");
const FLIGHTS: [u64; 4] = [0, 250, 1000, 5000];
const ALL: u64 = (1 << 48) - 1;
type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
struct Scheduled {
    case: usize,
    id: usize,
    transfer: bool,
    variants: Vec<Limit>,
}
#[derive(Deserialize)]
struct Limit {
    limit: [u64; 3],
    fill: [u32; 4],
}

#[derive(Deserialize)]
struct Pack {
    unit: u64,
    isolated: bool,
    locator_records: u64,
    data_width: u64,
    locator_width: u64,
    tickets: u64,
    metadata_bytes: u64,
    memory_bps: u64,
    allocated: u64,
    units: u64,
    read_increment: u64,
    data_records: u64,
}

#[derive(Deserialize, Serialize, PartialOrd, Ord, Eq, PartialEq, Clone)]
struct Key {
    layout: String,
    detach: bool,
    pb: u64,
    slow: u64,
    scenario: String,
    replace: bool,
    churn: bool,
}

#[derive(Deserialize)]
struct Price {
    #[serde(flatten)]
    key: Key,
    placement: String,
    pack: Pack,
    standalone_catalog: Option<bool>,
    masks: [u64; 7],
    pass: [u32; 7],
    limits: Vec<Option<u64>>,
    all_limit: Option<u64>,
    minimum_hot_bytes: Option<u64>,
    case190_hit: Bill,
    case190_miss: Bill,
}

#[derive(Deserialize)]
struct Bill {
    fits: bool,
    read: u64,
    write: u64,
    source: u64,
    target: u64,
    query: u64,
}

type Matrix = [[[u64; 4]; 32]; 4];

fn timing(dir: &Path, spec: &Value) -> Result<BTreeMap<String, Matrix>> {
    let bytes = fs::read(dir.join("schedule.out"))?;
    let prior = fs::read(dir.join("splice.json"))?;
    let raw = fs::read(dir.join("chronology.json"))?;
    let receipt: Value = serde_json::from_slice(&prior)?;
    let mut schedule: Value = serde_json::from_slice(&bytes)?;
    if sha256_hex(&prior) != spec["splice_sha256"]
        || sha256_hex(&bytes) != spec["schedule_sha256"]
        || schedule["probe_sha256"] != sha256_hex(&raw)
        || receipt["roots"]["chronology.json"] != sha256_hex(&raw)
        || schedule["modes"] != json!(["Pipeline", "Mixed", "Turn"])
        || schedule["flights_ns"] != json!(FLIGHTS)
    {
        return Err("wrong clock binding".into());
    }
    let rows: Vec<Scheduled> = serde_json::from_value(schedule["rows"].take())?;
    if rows.len() != 112 {
        return Err("missing calendars".into());
    }
    let mut out = BTreeMap::new();
    for (index, name) in [(6, "Shift"), (9, "Fresh")] {
        let profile = &schedule["variants"][index];
        if profile["shape"] != name || profile["price"]["page"] != 1024 {
            return Err("wrong origin".into());
        }
        let ns: [u64; 32] = serde_json::from_value(profile["ns"].clone())?;
        for (id, span) in [("primary", 0..48), ("transfer", 48..112)] {
            let mut masks = [[[0u64; 4]; 32]; 4];
            for (i, case) in span.enumerate() {
                let r = &rows[case];
                if r.id != 4 * i + 2 || r.case != case || r.transfer != (case >= 48) {
                    return Err("calendar aliases".into());
                }
                let v = &r.variants[index];
                for (j, &flight) in FLIGHTS.iter().enumerate() {
                    for (g, &base) in ns.iter().enumerate() {
                        let m = &mut masks[j][g];
                        for (dst, cap) in m.iter_mut().zip(v.limit) {
                            if base + flight <= cap {
                                *dst |= 1 << i;
                            }
                        }
                        if v.fill[j] >> g & 1 == 1 {
                            m[3] |= 1 << i;
                        }
                        if m[3] & !m[0] != 0 || m[2] & !m[1] != 0 || m[1] & !m[0] != 0 {
                            return Err("impossible online or client claim".into());
                        }
                    }
                }
            }
            out.insert(format!("{id}_{name}"), masks);
        }
    }
    Ok(out)
}

fn score(clocks: &Matrix, available: u64) -> Value {
    let by_flight: Vec<_> = clocks
        .iter()
        .enumerate()
        .map(|(f, values)| {
            let model = values[0].map(|m| (m & available).count_ones());
            let mut timed = [0; 4];
            let mut complete = [0; 4];
            for price in &values[1..] {
                for k in 0..4 {
                    let hits = price[k] & available;
                    timed[k] += hits.count_ones();
                    complete[k] += u32::from(hits == available);
                }
            }
            json!({"flight":FLIGHTS[f],"model":model,"timed":timed,"all_available":complete})
        })
        .collect();
    json!({"mask":(available!=u64::MAX).then_some(available),"calendars":available.count_ones(),"counts":by_flight})
}

fn validate(p: &Price, direct: bool) -> Result<()> {
    if p.limits.len() != 48
        || p.all_limit != p.limits.iter().copied().min().flatten()
        || p.pass != p.masks.map(u64::count_ones)
        || p.standalone_catalog.is_some() != direct
        || p.masks.iter().any(|m| m & !ALL != 0)
        || p.limits.iter().flatten().any(|&c| c > 1000000)
    {
        return Err("malformed price masks".into());
    }
    for (j, ppm) in [0, 100000, 250000, 500000, 1000000].into_iter().enumerate() {
        let mask = p.limits.iter().enumerate().fold(0, |mask, (i, t)| {
            mask | (u64::from(t.is_some_and(|t| t >= ppm)) << i)
        });
        if mask != p.masks[j] {
            return Err("threshold differs from recorded mask".into());
        }
    }
    if direct {
        let x = &p.pack;
        let full = p.key.pb * 10_000_000_000;
        let memory = p
            .all_limit
            .map(|limit| (full * (1000000 - limit)).div_ceil(1000000) * 64);
        let paid = if p.standalone_catalog == Some(true) {
            if x.isolated { 80 } else { 1 }
        } else {
            0
        };
        let unit = x.unit;
        let width = p
            .placement
            .split('-')
            .next_back()
            .ok_or("width")?
            .parse::<u64>()?;
        let k = if p.key.detach || p.key.layout == "Image" {
            225u64
        } else {
            25
        };
        let data = if x.isolated {
            k.next_multiple_of(80)
        } else {
            k
        };
        if ![1, 512, 4096].contains(&unit)
            || x.tickets != 0
            || x.locator_records != paid
            || x.memory_bps != 3125000
            || x.metadata_bytes != 512
            || x.data_records != data
            || x.data_width != width.next_multiple_of(unit)
            || x.locator_width != 4160u64.next_multiple_of(unit)
            || p.minimum_hot_bytes != memory
            || x.allocated != paid * x.locator_width + data * x.data_width
            || x.units != (x.allocated * 4096).div_ceil(4160) + 576
        {
            return Err("unpaid direct material".into());
        }
        let hit = &p.case190_hit;
        let miss = &p.case190_miss;
        let rate = |n: u64| (200000000 * (16 * 4 + 9 * n)).div_ceil(4 * 4096);
        let extra = rate(x.locator_width);
        let head = p.key.pb * 4000000000;
        let mut cap = None;
        if hit.fits {
            let shared = head
                .checked_sub(hit.read + hit.write)
                .ok_or("direct pool exceeded")?;
            let source = (p.key.pb * 1280000000)
                .checked_sub(hit.source)
                .ok_or("direct source exceeded")?;
            let remaining =
                shared.min(source * 6 + x.read_increment.div_ceil(6) * 6 - x.read_increment);
            cap = Some((remaining * 1000000 / extra).min(1000000));
        }
        if hit.query != rate(x.data_width) + 3125000
            || hit.query + extra != miss.query
            || hit.read + extra != miss.read
            || hit.write != miss.write
            || hit.target != miss.target
            || hit.source + (extra + x.read_increment).div_ceil(6)
                != miss.source + x.read_increment.div_ceil(6)
            || cap != p.limits[47]
            || miss.fits != (cap == Some(1000000))
        {
            return Err("wrong marginal direct service".into());
        }
    }
    Ok(())
}

fn policies(group: &[Price]) -> Result<Value> {
    if group.len() != 14 {
        return Err("missing static policy".into());
    }
    let mut ids = BTreeSet::new();
    let mut fixed = [0u32; 7];
    let mut oracle = [0u64; 7];
    let mut winners = [0usize; 7];
    let mut best = [0u64; 7];
    let mut candidates = Vec::new();
    for (policy_id, r) in group.iter().enumerate() {
        let direct = r.standalone_catalog.is_some();
        if !ids.insert((&r.placement, r.standalone_catalog)) {
            return Err("repeated choice".into());
        }
        let kind = if direct {
            if r.standalone_catalog == Some(true) {
                "standalone"
            } else {
                "fused"
            }
        } else {
            "original"
        };
        let options = [
            0,
            1,
            2,
            3,
            4,
            if direct { 4 } else { 5 },
            if direct { 0 } else { 4 },
        ];
        for (i, &index) in options.iter().enumerate() {
            let m = r.masks[index];
            oracle[i] |= m;
            if m.count_ones() > fixed[i] {
                fixed[i] = m.count_ones();
                best[i] = m;
                winners[i] = policy_id;
            }
        }
        candidates.push(json!([r.placement, kind, r.all_limit]));
    }
    Ok(
        json!({"best":best,"static":fixed,"union":oracle,"free":oracle.map(u64::count_ones),
        "winners":winners,"cache_limits":candidates}),
    )
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [data] = args.as_slice() else {
        return Err("usage: edge-join DATA".into());
    };
    let dir = Path::new(data);
    let spec: Value = serde_json::from_slice(SPEC)?;
    let clocks = timing(dir, &spec)?;
    let mut groups: BTreeMap<(Key, u64, bool), Vec<Price>> = BTreeMap::new();
    let mut available = BTreeSet::from([ALL]);
    let mut digests = vec![];
    for (direct, name, n) in [(false, "price.out", 5760), (true, "direct-price.out", 7680)] {
        let raw = fs::read(dir.join(name))?;
        let mut input: Value = serde_json::from_slice(&raw)?;
        let hash = sha256_hex(&raw);
        if input["plan_sha256"] != sha256_hex(SPEC)
            || input["qualification_evidence"] != false
            || direct && input["extension_sha256"] != sha256_hex(DIRECT)
            || !direct && !std::str::from_utf8(DIRECT)?.contains(&hash)
        {
            return Err("incorrect placement binding".into());
        }
        digests.push(hash);
        let entries: Vec<Price> = serde_json::from_value(input["rows"].take())?;
        if entries.len() != n {
            return Err("incorrect deployment grid".into());
        }
        for r in entries {
            validate(&r, direct)?;
            available.extend(r.masks);
            groups
                .entry((r.key.clone(), r.pack.unit, r.pack.isolated))
                .or_default()
                .push(r);
        }
    }
    if groups.len() != 960 {
        return Err("missing policy group".into());
    }
    let mut comparisons = vec![];
    for ((key, unit, isolated), members) in groups {
        let scores = policies(&members)?;
        available.extend(serde_json::from_value::<[u64; 7]>(scores["union"].clone())?);
        comparisons.push(json!({"policy":key,"unit":unit,"isolated":isolated,"scores":scores}));
    }
    let matched: Vec<_> = available
        .into_iter()
        .map(|a| score(&clocks["primary_Shift"], a))
        .collect();
    let epochs: Vec<_> = clocks
        .iter()
        .map(|(name, mask)| {
            let valid = if name.starts_with("transfer") {
                u64::MAX
            } else {
                ALL
            };
            json!({"name":name,"timeline":score(mask,valid)})
        })
        .collect();
    println!(
        "{}",
        json!({"schema":"qoredb-edge/joint/v1","qualification_evidence":false,
        "plan_sha256":sha256_hex(SPEC),"schedule_sha256":spec["schedule_sha256"],"price_sha256":digests,
        "clock_commitment":digest_of(&clocks)?,"order":["Pipeline","Mixed","Turn","Fill"],
        "stages":["hit","10%","25%","50%","100%","all_cold","entry_present_locator_cold"],
        "epochs":epochs,"matched":matched,"comparisons":comparisons})
    );
    Ok(())
}
