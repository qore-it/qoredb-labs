use super::{Plan, Result, SPEC, Schedule, reverse, sha256_hex, witness};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, Cursor},
    path::Path,
};

const FOLLOW: &[u8] = include_bytes!("../../../../../docs/research/prefix-stripes.md");
type Choice = (u64, [Option<Schedule>; 5]);
type Evidence = (u64, Option<Schedule>, Vec<Choice>);

fn adjusted(p: &Plan, ns: u64, fees: u64) -> Plan {
    let mut priced = p.clone();
    for j in &mut priced.lanes[1] {
        j.serial_ns = ns;
        j.held_bytes += fees;
    }
    priced
}

fn validate(p: &Plan, prior: &Value, evidence: &Evidence) -> Result<Value> {
    let (max, winning, runs) = evidence;
    if *max > 100160 || winning.is_some() != (*max != 0) || runs.len() != 4 {
        return Err("invalid bulk price or coverage".into());
    }
    if let Some(s) = winning {
        let variant = adjusted(p, *max, 0);
        if s.step_ns != 32000 || !reverse::feasible(&variant, "Pipeline", 32000) {
            return Err("unattainable bulk price".into());
        }
        witness::check(&variant, "Pipeline", s, false)?;
    }
    if *max < 100160 && reverse::feasible(&adjusted(p, max + 1, 0), "Pipeline", 32000) {
        return Err("suboptimal bulk price".into());
    }
    let mut widths = vec![];
    for ((k, paths), expected) in runs.iter().zip([1, 2, 4, 8]) {
        if *k != expected {
            return Err("wrong lane count".into());
        }
        let fee = if *k == 1 { 0 } else { 2 * 32 * k };
        let ns = 160 + 100000 / k + fee;
        let profile = adjusted(p, ns, fee);
        let mut items = vec![];
        for (idx, name) in ["Pipeline", "Turn", "Mixed"].into_iter().enumerate() {
            let path = &paths[idx];
            if reverse::feasible(&profile, name, 32000) != path.is_some() {
                return Err(format!("wrong {name} verdict/{k}").into());
            }
            if let Some(s) = path {
                if s.step_ns != 32000 {
                    return Err("wrong fixed price".into());
                }
                items.push(witness::check(&profile, name, s, false)?);
            } else {
                items.push(Value::Null);
            }
        }
        items.push(witness::timer(
            &profile, "Pipeline", 0, "Greedy", &paths[3],
        )?);
        items.push(witness::timer(&profile, "Pipeline", 0, "Lead", &paths[4])?);
        if paths[0].is_none() && paths[1..].iter().any(Option::is_some)
            || paths[1].is_some() && paths[2].is_none()
            || paths[0].is_some() && ns > *max
        {
            return Err("mode above ceiling".into());
        }
        if *k == 1 {
            let compare = [
                &prior[4]["probe"],
                &prior[7]["probe"],
                &prior[8]["probe"],
                &prior[4]["timers"][0],
            ];
            if compare
                .iter()
                .zip(paths)
                .any(|(a, b)| a.is_object() != b.is_some())
            {
                return Err("one lane differs from original State".into());
            }
        }
        widths.push(json!({"k":k,"fee":fee,"ns":ns,"results":items}));
    }
    Ok(json!({"limit_ns":max,"widths":widths}))
}

fn cross(bytes: &[u8], rows: &[Value]) -> Result<Vec<Value>> {
    let mut storage = vec![];
    for raw in Cursor::new(bytes).lines() {
        let line = raw?;
        if !line.contains("\"Array8\"") || !line.contains("\"Uniform\"") {
            continue;
        }
        let r: Value = serde_json::from_str(&line)?;
        let id = r["id"].as_u64().ok_or("bad id")? as usize;
        if id % 4 != 2 {
            continue;
        }
        let test = &rows[id / 4];
        let pb = r["pb"].as_u64().ok_or("size")?;
        if test["id"] != id
            || test["family"] != "primary"
            || r["layout"] != "Array8"
            || r["demand"] != "Uniform"
        {
            return Err("wrong placement".into());
        }
        for (idx, name) in [(0, "Raw"), (3, "Blend")] {
            let b = &r["samples"][idx];
            let rate = |field: &str| b[field].as_u64().ok_or("bad price");
            let source = b["source"]
                .as_array()
                .ok_or("source")?
                .iter()
                .filter_map(Value::as_u64)
                .max()
                .ok_or("owner")?;
            let mut allowed = vec![];
            for k in [1, 2, 4, 8] {
                let extra = if k == 1 {
                    0
                } else {
                    64 * k * 100 * test["bulk"].as_u64().ok_or("missing bulk")?
                };
                let fits = rate("blockers")? == 0
                    && rate("read")? + rate("write")? + 2 * extra <= pb * 4_000_000_000
                    && source + extra <= pb * 1_280_000_000
                    && rate("target")? + extra <= pb * 1_920_000_000;
                allowed.push(fits);
            }
            storage.push(json!({"id":id,"pb":pb,"slow":r["slow"],"shape":name,"allowed":allowed}));
        }
    }
    if storage.len() != 384 {
        return Err("incomplete storage screen".into());
    }
    Ok(storage)
}

pub(super) fn run(args: &[String]) -> Result<()> {
    let [baseline, input, original, ledger, extra, proofs] = args else {
        return Err(
            "usage: prefix-audit stripes MIX TIMING PROOFS LEDGER STRIPES STRIPE_DIR".into(),
        );
    };
    let spec: Value = serde_json::from_slice(SPEC)?;
    let mix = fs::read(baseline)?;
    let prices = fs::read(ledger)?;
    let raw = fs::read(extra)?;
    let cases: Value = serde_json::from_slice(&raw)?;
    let prior = fs::read(input)?;
    if sha256_hex(&mix) != spec["mix_sha256"]
        || sha256_hex(&prices) != spec["ledger_sha256"]
        || cases["schema"] != "qoredb-prefix/stripes/v1"
        || cases["qualification_evidence"] != false
        || cases["plan_sha256"] != sha256_hex(SPEC)
        || cases["extension_sha256"] != sha256_hex(FOLLOW)
        || !std::str::from_utf8(FOLLOW)?.contains(&sha256_hex(&prior))
        || cases["rows"].as_array().is_none_or(|a| a.len() != 112)
        || fs::read_dir(proofs)?.count() != 112
    {
        return Err("stripe study binding".into());
    }
    let source: Value = serde_json::from_slice(&mix)?;
    let timing: Value = serde_json::from_slice(&prior)?;
    let mut rows = vec![];
    for (name, n) in [("primary", 192), ("fresh", 256)] {
        for id in (2..n).step_by(4) {
            let proof = fs::read(Path::new(original).join(name).join(format!("{id}.json")))?;
            let (p, _): (Plan, serde::de::IgnoredAny) = serde_json::from_slice(&proof)?;
            let data = fs::read(Path::new(proofs).join(format!("{name}-{id}.json")))?;
            let expected = json!({"id":id,"family":name,"sha256":sha256_hex(&data)});
            if cases["rows"][rows.len()] != expected
                || source[name]["timing"]["rows"][id]["plan_sha256"]
                    != sha256_hex(&serde_json::to_vec(&p)?)
            {
                return Err("wrong State input or proof".into());
            }
            let mut result = validate(
                &p,
                &timing[name][id]["results"],
                &serde_json::from_slice(&data)?,
            )
            .map_err(|e| format!("{name} {id}: {e}"))?;
            result["id"] = json!(id);
            result["family"] = json!(name);
            result["bulk"] = json!(p.lanes[1].len());
            rows.push(result);
        }
    }
    let cold = cross(&prices, &rows)?;
    println!(
        "{}",
        json!({"schema":"qoredb-prefix/stripe-audit/v1","qualification_evidence":false,
        "extension_sha256":sha256_hex(FOLLOW),"source_sha256":sha256_hex(&raw),
        "modes":["Pipeline","Turn","Mixed","Greedy","Lead"],"rows":rows,"storage":cold})
    );
    Ok(())
}
