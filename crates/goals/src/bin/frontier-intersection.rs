//! Check every intersection by calendar bit sets, independent of frontier-join.
use qoredb_goals::{
    canonical::sha256_hex,
    frontier_space::{Architecture, Design, Plan, Row, Terms},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    error::Error,
    fs,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Default)]
struct Times {
    ready: [u64; 3],
    greedy: [u64; 3],
    fill: [u64; 3],
    max: [Vec<Option<u64>>; 3],
}

fn checked(v: &Value) -> Result<u64> {
    v.as_u64().ok_or("integer required".into())
}
fn string(v: &Value) -> Result<&str> {
    v.as_str().ok_or("label required".into())
}
fn term(t: Terms) -> usize {
    match t {
        Terms::None => 0,
        Terms::Borrow => 1,
        Terms::Literal => 2,
    }
}
fn flag(value: bool) -> u8 {
    u8::from(value)
}

type Slot = (String, u64, String);
fn clocks(v: &Value) -> Result<BTreeMap<Slot, Times>> {
    let mut clocks: BTreeMap<Slot, Times> = BTreeMap::new();
    let mut rows = v["rows"]
        .as_array()
        .ok_or("no release limits")?
        .iter()
        .collect::<Vec<_>>();
    rows.sort_by_key(|r| r["id"].as_u64());
    for r in rows {
        let key = (
            string(&r["family"])?.into(),
            checked(&r["bulk_ns"])?,
            string(&r["mode"])?.into(),
        );
        let group = clocks.entry(key).or_default();
        let j = term(serde_json::from_value(r["index"].clone())?);
        let i = group.max[j].len();
        if i >= 64 || checked(&r["id"])? != i as u64 * 4 + 2 {
            return Err("missing or repeated calendar".into());
        }
        group.max[j].push(r["max_ns"].as_u64());
        if r["probe"] == true {
            group.ready[j] |= 1 << i;
        }
        if r["greedy"] == true {
            group.greedy[j] |= 1 << i;
        }
        if r["fill"] == true {
            group.fill[j] |= 1 << i;
        }
    }
    Ok(clocks)
}

type Key = (u128, String, u128, u128, bool);
fn resource_key(r: &Row) -> Key {
    let s = r.scenario;
    (
        s.pb,
        format!("{:?}", s.placement),
        s.helper_pct,
        s.small,
        s.private,
    )
}

fn verify(
    plan: &Plan,
    group: &Value,
    t: &Times,
    prices: &BTreeMap<Key, Vec<Row>>,
) -> Result<usize> {
    let expected = &group["result"];
    let series = if group["family"] == "primary" {
        &plan.mix_small[..3]
    } else {
        &plan.mix_small[3..]
    };
    let n = series.len() * 16;
    if t.max.iter().any(|v| v.len() != n) {
        return Err("clock count".into());
    }
    let cached = group["cached"].as_bool().ok_or("cache")?;
    let demand = checked(&group["coverage"])? as usize;
    if demand >= 5 {
        return Err("demand".into());
    }
    let mut fit = [0u64; 3];
    let mut best = [0u32; 4];
    let mut union = [0u64; 4];
    let mut best_index = 0;
    let mut scales = vec![u128::MAX; n];
    let mut costs = vec![];
    for &s in series {
        for private in [false, true] {
            let key = (
                checked(&group["pb"])?.into(),
                string(&group["placement"])?.into(),
                checked(&group["helper"])?.into(),
                s,
                private,
            );
            costs.push(prices.get(&key).ok_or("unknown physical case")?);
        }
    }
    for (idx, d) in Design::all().iter().enumerate() {
        let j = if d.architecture == Architecture::Side {
            0
        } else {
            term(d.terms)
        };
        let mut bits = 0;
        for (k, rows) in costs.iter().enumerate() {
            let price = rows.get(idx).ok_or("short price grid")?;
            if price.design != *d {
                return Err("design permutation".into());
            }
            let block = 0x5555u64 << (16 * (k / 2) + k % 2);
            let charge = if cached {
                price.cached[demand]
            } else {
                price.cold[demand]
            };
            if charge.failed == 0 {
                bits |= block;
            }
            let mut set = t.ready[j] & block;
            while set != 0 {
                let position = set.trailing_zeros() as usize;
                scales[position] = scales[position].min(charge.min_ppm);
                set &= set - 1;
            }
        }
        fit[j] |= bits;
        let mask = [
            bits,
            bits & t.ready[j],
            bits & t.greedy[j],
            bits & t.fill[j],
        ];
        if expected["by_design"][idx] != format!("{:016x}", mask[1]) {
            return Err("wrong design mask".into());
        }
        if mask[1].count_ones() > best[1] {
            best_index = idx;
        }
        for (i, m) in mask.into_iter().enumerate() {
            union[i] |= m;
            best[i] = best[i].max(m.count_ones());
        }
    }
    let upper: Vec<_> = (0..n)
        .map(|i| {
            (0..3)
                .filter(|&j| fit[j] & (1 << i) != 0)
                .filter_map(|j| t.max[j][i])
                .max()
        })
        .collect();
    let at = upper
        .iter()
        .flatten()
        .copied()
        .filter(|&x| u128::from(x) >= plan.probe_ns)
        .min();
    let hardware_count = |ns: u128| {
        upper
            .iter()
            .flatten()
            .filter(|&&v| u128::from(v) >= ns)
            .count()
    };
    let mut counts = vec![];
    for &seal in &plan.seal_ns {
        for &flight in &plan.flight_ns {
            counts.push([
                hardware_count(seal + flight),
                hardware_count(2 * (seal + 2 * flight) + plan.decision_cpu_ns),
            ]);
        }
    }
    let ceilings: Vec<_> = plan
        .flight_ns
        .iter()
        .map(|&l| {
            let time = at.map(u128::from);
            [
                time.and_then(|n| n.checked_sub(l)),
                time.and_then(|n| n.checked_sub(plan.decision_cpu_ns + 4 * l))
                    .map(|v| v / 2),
            ]
        })
        .collect();
    let worst = scales.into_iter().max().filter(|&p| p != u128::MAX);
    let report = json!({"fixed":best,"free":union.map(u64::count_ones),"masks":union.map(|m|format!("{m:016x}")),
        "best":best_index,"by_design":expected["by_design"],"tightest":at,"worst_ppm":worst,
        "hardware":counts,"ceilings":ceilings,"zero_step":hardware_count(0)});
    if report != *expected || expected["by_design"].as_array().map(Vec::len) != Some(49) {
        return Err("intersection, common provision or hardware mismatch".into());
    }
    Ok(n)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [p, r, t, j] = args.as_slice() else {
        return Err("usage: frontier-intersection PLAN RESOURCES CLOCKS JOINT".into());
    };
    let data = fs::read(p)?;
    let plan = Plan::parse(&data)?;
    let release = clocks(&serde_json::from_slice(&fs::read(t)?)?)?;
    let mut prices = BTreeMap::<Key, Vec<Row>>::new();
    for line in fs::read_to_string(r)?.lines() {
        let row = serde_json::from_str(line)?;
        prices.entry(resource_key(&row)).or_default().push(row);
    }
    let mut seen = BTreeSet::new();
    let mut tests = 0;
    let joint = fs::read_to_string(j)?;
    for line in joint.lines() {
        let row: Value = serde_json::from_str(line)?;
        let key = (
            string(&row["family"])?.into(),
            checked(&row["bulk_ns"])?,
            string(&row["mode"])?.into(),
        );
        let table = release.get(&key).ok_or("unknown release")?;
        let context = (
            key,
            checked(&row["pb"])?,
            string(&row["placement"])?.to_owned(),
            checked(&row["helper"])?,
            flag(row["cached"].as_bool().ok_or("cache")?),
            checked(&row["coverage"])?,
        );
        if !seen.insert(context) {
            return Err("repeated intersection".into());
        }
        tests += verify(&plan, &row, table, &prices)?;
    }
    let count = seen.len();
    if count != 2 * plan.modes.len() * plan.bulk_ns.len() * plan.sizes_pb.len() * 3 * 2 * 2 * 5 {
        return Err("incomplete joint frontier".into());
    }
    println!(
        "{}",
        json!({"schema":"qoredb-frontier/intersection/v1","plan_sha256":sha256_hex(&data),
        "joint_sha256":sha256_hex(joint.as_bytes()),"contexts":count,"calendars":tests,
        "decisions":tests*49,"hardware":count*plan.seal_ns.len()*plan.flight_ns.len()*2,
        "ok":true,"qualification_evidence":false})
    );
    Ok(())
}
