use super::{FLIGHTS, Graph, Result, SIZES};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{BufRead, Cursor},
};

#[derive(Deserialize)]
struct Width {
    k: usize,
    limit: [u64; 3],
    fill: Vec<(u64, Option<String>)>,
}

#[derive(Deserialize)]
struct Bound {
    case: usize,
    id: usize,
    widths: [Width; 4],
}

#[derive(Serialize)]
pub(super) struct Budgets {
    #[serde(skip)]
    bounds: Vec<Bound>,
    rows: Vec<Supply>,
}

#[derive(Serialize)]
struct Supply {
    id: usize,
    pb: u64,
    slow: u64,
    shape: &'static str,
    bulk: u64,
    allowed: [bool; 4],
    extra: [u64; 4],
}

fn temporary(k: usize) -> u64 {
    (2 * k as u64 - 1) * 64
}

pub(super) fn budgets(ledger: &[u8], mix: &Value, rows: Value) -> Result<Budgets> {
    let bounds: Vec<Bound> = serde_json::from_value(rows)?;
    if bounds.len() != 112 {
        return Err("missing calendars".into());
    }
    for (i, c) in bounds.iter().enumerate() {
        if c.case != i
            || c.id != if i < 48 { 4 * i + 2 } else { 4 * (i - 48) + 2 }
            || c.widths.each_ref().map(|w| w.k) != SIZES
        {
            return Err("wrong case mapping".into());
        }
    }
    let mut rows = vec![];
    for line in Cursor::new(ledger).lines() {
        let line = line?;
        if !line.contains("\"Array8\"") || !line.contains("\"Uniform\"") {
            continue;
        }
        let r: Value = serde_json::from_str(&line)?;
        let id = r["id"].as_u64().ok_or("missing calendar id")? as usize;
        if id % 4 != 2 {
            continue;
        }
        if id >= 192 || r["layout"] != "Array8" || r["demand"] != "Uniform" {
            return Err("wrong deployment".into());
        }
        let pb = r["pb"].as_u64().ok_or("size")?;
        let slow = r["slow"].as_u64().ok_or("link")?;
        let bulk = mix["primary"]["timing"]["rows"][id]["case"]["bulk"]
            .as_u64()
            .ok_or("bulk")?;
        let extra = SIZES.map(|k| 2 * temporary(k) * 100 * bulk);
        for (index, shape) in [(0, "Raw"), (3, "Blend")] {
            let r = &r["samples"][index];
            let source = r["source"]
                .as_array()
                .ok_or("source")?
                .iter()
                .filter_map(Value::as_u64)
                .max()
                .ok_or("owners")?;
            let target = r["target"].as_u64().ok_or("target")?;
            let io = r["read"].as_u64().ok_or("reads")? + r["write"].as_u64().ok_or("writes")?;
            let allowed = extra.map(|add| {
                r["blockers"] == 0
                    && io + 2 * add <= 4_000_000_000 * pb
                    && source + add <= 1_280_000_000 * pb
                    && target + add <= 1_920_000_000 * pb
            });
            rows.push(Supply {
                id,
                pb,
                slow,
                shape,
                bulk,
                allowed,
                extra,
            });
        }
    }
    if rows.len() != 384 {
        return Err("missing storage screen".into());
    }
    Ok(Budgets { bounds, rows })
}

#[derive(Default, Serialize)]
struct Totals {
    n: u32,
    count: [u32; 4],
}
impl Totals {
    fn add(&mut self, flags: [bool; 4]) {
        self.n += 1;
        for (dest, pass) in self.count.iter_mut().zip(flags) {
            *dest += u32::from(pass);
        }
    }
}

fn fits(c: &Bound, idx: usize, ns: u64) -> Result<[bool; 4]> {
    let b = &c.widths[idx];
    let i = b
        .fill
        .binary_search_by_key(&ns, |v| v.0)
        .map_err(|_| "unknown Fill price")?;
    let [server, mixed, turn] = b.limit.map(|cap| ns <= cap);
    let online = b.fill[i].1.is_some();
    if (online || mixed) && !server || turn && !mixed {
        return Err("invalid time bound".into());
    }
    Ok([server, mixed, turn, online])
}

pub(super) fn score(graphs: &[Graph], b: &Budgets) -> Result<Vec<Value>> {
    let mut out = vec![];
    for g in graphs {
        let idx = SIZES.iter().position(|&k| g.k == k).unwrap();
        let local = &graphs[g.id / 6 * 6 + 3];
        for (column, &flight) in FLIGHTS.iter().enumerate() {
            let ns = g.times[column];
            let earlier = match g.arm.as_str() {
                "Known" => local.times[0] - 160,
                "Resident" => local.times[column],
                _ => 0,
            };
            let prior_frame = (earlier * 9 * 5).div_ceil(4);
            if prior_frame > 10_000_000 {
                return Err("prepayment exceeds prior frame".into());
            }
            let mut primary = Totals::default();
            let mut fresh = Totals::default();
            let mut accepted = vec![];
            for c in &b.bounds {
                let flags = fits(c, idx, ns)?;
                if c.case < 48 {
                    primary.add(flags);
                } else {
                    fresh.add(flags);
                }
                accepted.push(flags);
            }
            let mut costs = BTreeMap::new();
            for s in &b.rows {
                let key = format!("p{}_{}_{}", s.pb, s.shape, s.slow);
                let total = costs.entry(key).or_insert_with(Totals::default);
                if s.allowed[idx] {
                    total.add(accepted[s.id / 4]);
                }
            }
            out.push(json!({"id":g.id,"arm":g.arm,"k":g.k,"pieces":g.pieces,"skew":g.skew,
                "flight":flight,"ns":ns,"max_flight":g.limit,"scratch_bytes":(g.k-1)*384,"held_extra":192,
                "source_summary_bytes":temporary(g.k),"wire_body_bytes":200000,
                "proof_messages":if g.arm=="Joined"||g.arm=="Resident"{4}else{2},
                "prior_frame_ns":prior_frame,"cache_bytes":if g.arm=="Resident"{1_800_000}else{0},
                "active_ns":g.active_ns,"primary":primary,"fresh":fresh,"storage":costs}));
        }
    }
    Ok(out)
}
