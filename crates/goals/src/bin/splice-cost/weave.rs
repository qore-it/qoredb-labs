//! Weave 025: price measured run depths over the retained Select prior.
use super::super::*;
use super::{Files, PROFILE, Previous, group, inputs};
use qoredb_goals::{
    canonical::{digest_of, sha256_hex},
    temporal::compact::{self, Codec},
};
use std::collections::{BTreeMap, BTreeSet};

const PLAN: &[u8] = include_bytes!("../../../../../docs/research/weave-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../../docs/research/weave-protocol.md");
const COST: &[u8] = include_bytes!("../../../../../docs/research/weave-cost.md");
const EXTENSION: &[u8] = include_bytes!("../../../../../docs/research/select-compact.md");
const FROZEN: &str = "da14d31a77f7c0933f6a720bbdfe20bacc1a442b67eea85c1eeed88b54ff9ac6";
const GB: [u128; 5] = [8, 32, 128, 512, 2048];
const SHAPES: [&str; 4] = ["Forward", "Weave", "Corrections", "Ties"];
const LAYOUTS: [&str; 4] = ["Ticks", "Marks", "Order", "Pruned"];
const RUNS: [u128; 8] = [1, 2, 4, 8, 16, 32, 64, 128];
const MISSES: [u128; 3] = [0, 10_000, 1_000_000];

#[path = "weave_price.rs"]
mod price;
#[cfg(test)]
#[path = "weave_tests.rs"]
mod tests;

#[derive(Clone, Deserialize)]
pub(super) struct DepthRow {
    pub shape: String,
    pub layout: String,
    pub runs: u128,
    pub pages: u128,
    pub key_bytes: u128,
    pub work: u128,
    pub cold: u128,
    pub prefix_pages: u128,
    pub old_pages: u128,
    pub old_bytes: u128,
    #[serde(default)]
    pub witness: Option<Value>,
    #[serde(default)]
    pub builder: Option<Value>,
    #[serde(default)]
    pub index_sha256: Option<String>,
    #[serde(default)]
    pub pointers_sha256: Option<String>,
}

#[derive(Deserialize)]
struct Depth {
    schema: String,
    qualification_evidence: bool,
    plan_sha256: String,
    protocol_sha256: String,
    cost_sha256: String,
    rows: Vec<DepthRow>,
}

type Series = Vec<DepthRow>;
type Depths = BTreeMap<(String, String), Series>;

fn verify(dir: &Path) -> Result<()> {
    let frozen = fs::read(dir.join("frozen.sha256"))?;
    if sha256_hex(&frozen) != FROZEN {
        return Err("weave fixture changed".into());
    }
    for line in std::str::from_utf8(&frozen)?.lines() {
        if line.is_empty() {
            continue;
        }
        let (digest, name) = line.split_once("  ").ok_or("bad frozen line")?;
        if sha256_hex(&fs::read(dir.join(name))?) != digest {
            return Err(format!("frozen input changed: {name}").into());
        }
    }
    Ok(())
}

fn grid(rows: &[DepthRow]) -> Result<Depths> {
    if rows.len() != SHAPES.len() * LAYOUTS.len() * RUNS.len() {
        return Err("wrong depth grid".into());
    }
    let mut seen = BTreeSet::new();
    let mut out: Depths = BTreeMap::new();
    for row in rows {
        if !SHAPES.contains(&row.shape.as_str())
            || !LAYOUTS.contains(&row.layout.as_str())
            || !RUNS.contains(&row.runs)
            || row.pages == 0
            || row.key_bytes == 0
            || row.work == 0
            || row.cold == 0
            || row.cold > row.pages
            || row.work > row.key_bytes
            || row.prefix_pages < row.pages
            || (row.runs == 1) != (row.old_pages == 0 && row.old_bytes == 0)
            || !seen.insert((row.shape.clone(), row.layout.clone(), row.runs))
        {
            return Err(format!(
                "bad depth row {}/{}/{} p={} k={} w={} c={}",
                row.shape, row.layout, row.runs, row.pages, row.key_bytes, row.work, row.cold
            )
            .into());
        }
        out.entry((row.shape.clone(), row.layout.clone()))
            .or_default()
            .push(row.clone());
    }
    for shape in SHAPES {
        for layout in LAYOUTS {
            let found = out
                .get_mut(&(shape.into(), layout.into()))
                .ok_or("missing depth series")?;
            found.sort_by_key(|r| r.runs);
            if found.len() != RUNS.len() || found.iter().map(|r| r.runs).ne(RUNS) {
                return Err("incomplete depth series".into());
            }
            let mut prev: Option<&DepthRow> = None;
            for row in found.iter() {
                if let Some(p) = prev
                    && (row.pages < p.pages
                        || row.key_bytes < p.key_bytes
                        || row.prefix_pages < p.prefix_pages
                        || row.prefix_pages < row.old_pages + row.pages)
                {
                    return Err("depth inventory shrank".into());
                }
                if row.runs == 2
                    && (row.old_pages != found[0].pages || row.old_bytes != found[0].key_bytes)
                {
                    return Err("wrong first completed run".into());
                }
                prev = Some(row);
            }
        }
    }
    Ok(out)
}

fn check_plan(plan: &Value) -> Result<()> {
    if plan["schema"] != "qoredb-weave/study/v1"
        || plan["shapes"] != json!(SHAPES)
        || plan["layouts"] != json!(LAYOUTS)
        || plan["runs"] != json!(RUNS)
        || plan["physical_runs"] != 2
        || plan["keys"] != 16
        || plan["branches"] != 4
        || plan["band"] != 9
        || plan["record"] != 5120
        || plan["query"] != 4096
        || plan["query_bps"] != 200_000_000
        || plan["pb"] != json!([2, 10])
        || plan["helpers"] != json!([100, 25])
        || plan["allocation"] != json!([512, 4096])
        || plan["gb"] != json!(GB)
        || plan["positions"] != 8
    {
        return Err("wrong weave grid".into());
    }
    Ok(())
}

fn depth(dir: &Path) -> Result<Depths> {
    let bytes = fs::read(dir.join("depth.out"))?;
    let diagnostic = include_str!("../../../../../docs/research/weave-choice.md");
    if !diagnostic.contains(&sha256_hex(&bytes)) {
        return Err("unverified depth transcript".into());
    }
    let depth: Depth = serde_json::from_slice(&bytes)?;
    if depth.schema != "qoredb-weave/depth/v1"
        || depth.qualification_evidence
        || depth.plan_sha256 != sha256_hex(PLAN)
        || depth.protocol_sha256 != sha256_hex(PROTOCOL)
        || depth.cost_sha256 != sha256_hex(COST)
    {
        return Err("unbound depth rows".into());
    }
    grid(&depth.rows)
}

fn hash_bindings(dir: &Path, plan: &Value) -> Result<()> {
    for (name, field) in [
        ("select.json", "select_sha256"),
        ("compact-price.out", "price_sha256"),
        ("schedule.out", "schedule_sha256"),
    ] {
        if plan[field] != sha256_hex(&fs::read(dir.join(name))?) {
            return Err(format!("wrong weave binding: {name}").into());
        }
    }
    Ok(())
}

fn measured(dir: &Path) -> Result<Files> {
    let raw = fs::read(dir.join("compact.out"))?;
    let audit: Value = serde_json::from_slice(&fs::read(dir.join("audit-compact.out"))?)?;
    let physical: Value = serde_json::from_slice(&raw)?;
    if audit["ok"] != true
        || audit["sha256"] != sha256_hex(&raw)
        || physical["plan_sha256"] != sha256_hex(PROFILE)
        || physical["extension_sha256"] != sha256_hex(EXTENSION)
        || physical["qualification_evidence"] != false
    {
        return Err("unverified compact prior".into());
    }
    let row = physical["rows"]
        .as_array()
        .ok_or("no compact rows")?
        .iter()
        .find(|r| r["width"] == 4 && r["shape"] == "Corrections" && r["layout"] == "Ticks")
        .ok_or("missing Corrections Ticks")?;
    let facts = compact::history("Corrections", 4)?;
    let table = compact::make(&facts, "Corrections", Codec::Ticks, 4)?;
    let mut files: Files = serde_json::from_value(row["files"].clone())?;
    if files.index != table.bytes.len()
        || files.replay != 20480
        || files.sizes != table.sizes
        || files.longest != table.longest
        || files.occupancy != table.occupancy
        || files.auxiliary_pages * 4096 != files.index + files.replay
        || files.anchor != 384 + files.auxiliary_pages * 32
        || row["files"]["manifest"]["index.bin"] != sha256_hex(&table.bytes)
    {
        return Err("wrong Corrections Ticks directory".into());
    }
    files.compact_lookup = Some(Codec::Ticks.lookup(table.longest, 4));
    Ok(files)
}

fn predecessor(dir: &Path, grid: &Grid, edge: &Value) -> Result<()> {
    let raw = fs::read(dir.join("compact-price.out"))?;
    let price: Value = serde_json::from_slice(&raw)?;
    if price["schema"] != "qoredb-select/compact-price/v1"
        || price["qualification_evidence"] != false
        || price["plan_sha256"] != sha256_hex(PROFILE)
    {
        return Err("wrong predecessor price".into());
    }
    let files = measured(dir)?;
    let stored: Vec<&Value> = price["rows"]
        .as_array()
        .ok_or("no compact prices")?
        .iter()
        .filter(|r| {
            r["width"] == 4
                && r["shape"] == "Corrections"
                && r["layout"] == "Ticks"
                && r["whole_entry"] == true
        })
        .collect();
    if stored.len() != 32 {
        return Err("wrong predecessor count".into());
    }
    let mut matched = BTreeSet::new();
    for previous in edge["rows"]
        .as_array()
        .ok_or("no canopy prices")?
        .iter()
        .filter(|r| r["canopy"]["depth"] == 6)
    {
        let old: Previous = serde_json::from_value(previous.clone())?;
        old.check(previous, grid)?;
        let mut fresh = group(grid, &old, "Corrections", "Ticks", &files, true)?;
        fresh["width"] = json!(4);
        let key = (old.pb, old.slow, old.replace, old.churn, old.pack.unit);
        let row = stored
            .iter()
            .find(|r| {
                r["pb"].as_u64() == Some(key.0)
                    && r["slow"].as_u64() == Some(key.1)
                    && r["replace"].as_bool() == Some(key.2)
                    && r["churn"].as_bool() == Some(key.3)
                    && r["allocation"].as_u64() == Some(key.4)
            })
            .ok_or("missing predecessor row")?;
        if **row != fresh || !matched.insert(key) {
            return Err("predecessor price changed".into());
        }
    }
    if matched.len() != 32 {
        return Err("unmatched predecessor rows".into());
    }
    Ok(())
}

pub(crate) fn run(dir: &Path) -> Result<Value> {
    verify(dir)?;
    let plan: Value = serde_json::from_slice(PLAN)?;
    check_plan(&plan)?;
    hash_bindings(dir, &plan)?;
    let depth = depth(dir)?;
    let (edge, grid) = inputs(dir)?;
    predecessor(dir, &grid, &edge)?;
    let mut rows = vec![];
    for previous in edge["rows"]
        .as_array()
        .ok_or("no canopy prices")?
        .iter()
        .filter(|r| r["canopy"]["depth"] == 6)
    {
        let old: Previous = serde_json::from_value(previous.clone())?;
        for shape in SHAPES {
            for layout in LAYOUTS {
                let series = depth
                    .get(&(shape.into(), layout.into()))
                    .ok_or("missing depth series")?;
                for online in [false, true] {
                    for row in series {
                        rows.push(price::group(row, &old, &grid, online)?);
                    }
                }
            }
        }
    }
    if rows.len() != 32 * 16 * 8 * 2 {
        return Err("wrong weave deployment count".into());
    }
    Ok(
        json!({"schema":"qoredb-weave/price/v1","qualification_evidence":false,
    "plan_sha256":sha256_hex(PLAN),"protocol_sha256":sha256_hex(PROTOCOL),
    "cost_sha256":sha256_hex(COST),"depth_sha256":sha256_hex(&fs::read(dir.join("depth.out"))?),
    "predecessor_sha256":sha256_hex(&fs::read(dir.join("compact-price.out"))?),
    "predecessor_rows":32,
    "frozen_sha256":FROZEN,"shapes":SHAPES,"layouts":LAYOUTS,"runs":RUNS,
    "grid":{"keys":16,"branches":4,"band":9,"record":5120,"query":4096,
        "query_bps":200000000,"positions":8,"physical_runs":2},
    "miss_ppm":MISSES,"gb":GB,
    "stress":["resident","miss_1pct","cold_map","cold_map_and_fence","second_data","node_line"],
    "rows":rows}),
    )
}
