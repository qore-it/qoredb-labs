//! Splice lifetime comparison, retaining the exact independent Array8 bill.
#[path = "splice-cost/edge.rs"]
mod edge;
#[path = "splice-cost/frontier.rs"]
mod frontier;
#[path = "splice-cost/lifetime.rs"]
mod lifetime;
#[path = "topology-cost/service.rs"]
mod service;

use frontier::{Shape, Stats};
use lifetime::{LayoutPrice, Star};
use qoredb_goals::canonical::{digest_of, sha256_hex};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, env, error::Error, fs, path::Path};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const SPEC: &[u8] = include_bytes!("../../../../docs/research/splice-plan.json");
const NOTE: &[u8] = include_bytes!("../../../../docs/research/splice-cost.md");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/splice-protocol.md");

#[derive(Deserialize)]
pub struct Calendar {
    id: usize,
    pb: u128,
    history_bytes: u128,
    growth: u128,
    reads_bps: u128,
    writes_bps: u128,
    audit_bps: u128,
    repair_bps: u128,
    probe: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    Triple4,
    Pair4,
    Triple8,
    Scalar8,
    Array8,
    Local8,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Load {
    Scan,
    Uniform,
    Skew,
    Shifted,
}

struct Input {
    calendar: Calendar,
    bulk: u64,
}
type Grid = BTreeMap<(u64, u64, usize), Input>;
fn read(dir: &Path, spec: &Value) -> Result<Grid> {
    let mix = fs::read(dir.join("mix.json"))?;
    let ledger = fs::read(dir.join("ledger.ndjson"))?;
    if spec["mix_sha256"] != sha256_hex(&mix) || spec["ledger_sha256"] != sha256_hex(&ledger) {
        return Err("frozen splice inputs changed".into());
    }
    let mut mix: Value = serde_json::from_slice(&mix)?;
    let mut grid = BTreeMap::new();
    for cal in serde_json::from_value::<Vec<Calendar>>(mix["costs"].take())? {
        if cal.id % 4 != 2 {
            continue;
        }
        let row = &mix["primary"]["timing"]["rows"][cal.id];
        let bulk = row["case"]["bulk"].as_u64().ok_or("missing bulk count")?;
        if row["id"] != cal.id || row["case"]["arm"] != "State" || ![1, 5, 9].contains(&bulk) {
            return Err("wrong State mapping".into());
        }
        for slow in [100, 25] {
            let calendar = Calendar { ..cal };
            let key = (cal.pb as u64, slow, cal.id / 4);
            if grid.insert(key, Input { calendar, bulk }).is_some() {
                return Err("repeated deployment".into());
            }
        }
    }
    let mut matched = std::collections::BTreeSet::new();
    for line in std::str::from_utf8(&ledger)?
        .lines()
        .filter(|s| s.contains("\"Array8\"") && s.contains("\"Uniform\""))
    {
        let row: Value = serde_json::from_str(line)?;
        let id = row["id"].as_u64().ok_or("missing ID")? as usize;
        if id % 4 != 2 {
            continue;
        }
        let key = (
            row["pb"].as_u64().ok_or("no size")?,
            row["slow"].as_u64().ok_or("no rate")?,
            id / 4,
        );
        let p = &grid.get(&key).ok_or("unknown deployment")?.calendar;
        if row["layout"] != "Array8"
            || row["demand"] != "Uniform"
            || row["timing"] != p.probe
            || !matched.insert(key)
        {
            return Err("invalid prior row".into());
        }
        for (slot, body) in [(0, 1000000), (3, 625000)] {
            let bill = lifetime::bill(p, key.1, body);
            if serde_json::to_value(bill)? != row["samples"][slot] {
                return Err("original Array8 service drift".into());
            }
        }
    }
    if matched.len() != 192 || grid.len() != 192 {
        return Err("incomplete State grid".into());
    }
    Ok(grid)
}

fn deployment(
    grid: &Grid,
    s: &Stats,
    shape: Shape,
    price: LayoutPrice,
    pb: u64,
    slow: u64,
    body: u64,
) -> Result<Value> {
    let star = Star::new(s, shape, price, body);
    let mut masks = [0u64; 4];
    let mut group = vec![];
    let mut prior = 0u64;
    let mut receipts = vec![];
    let mut reference = vec![];
    for i in 0..48 {
        let input = grid.get(&(pb, slow, i)).ok_or("missing State slot")?;
        let p = &input.calendar;
        let before = lifetime::bill(p, slow, body);
        let charge = star.frame(body, input.bulk);
        if before.blockers == 0 {
            prior |= 1 << i;
        }
        if i % 16 == 0 {
            group.push(charge);
        }
        if charge != group[i / 16] {
            return Err("unequal bulk group".into());
        }
        let mut cells = vec![];
        for (j, bytes) in charge.bodies.into_iter().enumerate() {
            let b = lifetime::bill(p, slow, bytes);
            if j == 0
                && (b.stored < before.stored || b.read < before.read || b.write < before.write)
            {
                return Err("primary path got free savings".into());
            }
            for offset in [0, 2] {
                let cell = charge.check(&b, p.pb, slow, offset == 2);
                if cell.fits {
                    masks[j + offset] |= 1 << i;
                }
                cells.push((j + offset, cell));
            }
        }
        cells.sort_by_key(|c| c.0);
        if i == 47 {
            reference = cells.clone();
        }
        receipts.push(cells);
    }
    if masks[0] & !prior != 0
        || masks[2] & !prior != 0
        || masks[0] & !masks[2] != 0
        || masks[1] & !masks[3] != 0
    {
        return Err("invalid lifetime control".into());
    }
    Ok(
        json!({"page":s.page,"shape":shape.name(),"layout":price.authority,"siblings":price.siblings,
        "detach":price.retire,"pb":pb,"slow":slow,"scenario":if body==1000000 {"Raw"}else{"Blend"},
        "star":star,"prior":prior,"groups":group,"masks":masks,"pass":masks.map(u64::count_ones),
        "case190":reference,"bills_sha256":digest_of(&receipts)?}),
    )
}

fn produce(dir: &Path) -> Result<Value> {
    let spec: Value = serde_json::from_slice(SPEC)?;
    let grid = read(dir, &spec)?;
    let mut stats = vec![];
    let mut rows = vec![];
    for page in [256, 1024, 4096, 16384] {
        for shape in frontier::SHAPES {
            let s = frontier::stats(page, shape);
            for authority in ["Log", "Tree", "Image"] {
                for siblings in [1, 8, 64] {
                    for retire in [false, true] {
                        let price = LayoutPrice {
                            authority,
                            siblings,
                            retire,
                        };
                        for pb in [2, 10] {
                            for slow in [100, 25] {
                                for body in [1000000, 625000] {
                                    rows.push(deployment(&grid, &s, shape, price, pb, slow, body)?);
                                }
                            }
                        }
                    }
                }
            }
            stats.push(s);
        }
    }
    Ok(
        json!({"schema":"qoredb-splice/cost/v1","qualification_evidence":false,"plan_sha256":sha256_hex(SPEC),
        "protocol_sha256":sha256_hex(PROTOCOL),"cost_sha256":sha256_hex(NOTE),"prior_bills":grid.len()*2,
        "order":["Primary","Substitution","PrimaryOracle","SubstitutionOracle"],"stats":stats,"rows":rows}),
    )
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let study = match args.as_slice() {
        [data] => produce(Path::new(data))?,
        [mode, data] if mode == "edge" => edge::run(Path::new(data), false)?,
        [mode, data] if mode == "direct" => edge::run(Path::new(data), true)?,
        [mode, data] if mode == "canopy" => edge::canopy::run(Path::new(data))?,
        [mode, data] if mode == "select" => edge::select::run(Path::new(data))?,
        [mode, data] if mode == "weave" => edge::select::weave::run(Path::new(data))?,
        [mode, data] if mode == "compact" => edge::select::delta::run(Path::new(data))?,
        _ => {
            return Err("usage: splice-cost [edge|direct|canopy|select|compact|weave] DATA".into());
        }
    };
    println!("{study}");
    Ok(())
}
