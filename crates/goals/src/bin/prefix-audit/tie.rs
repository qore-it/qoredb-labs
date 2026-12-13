use super::{Plan, Result, SPEC, Schedule, reverse, sha256_hex, witness};
use serde_json::{Value, json};
use std::{fs, path::Path};

const SPEC_TIE: &[u8] = include_bytes!("../../../../../docs/research/prefix-tie.md");

fn control(v: &Value, spec: &Value) -> Result<Value> {
    let (p, paths): (Plan, [Option<Schedule>; 3]) = serde_json::from_value(v.clone())?;
    if p.schema != "qoredb-goals/envelope/v1"
        || json!(p.task) != spec["task"]
        || p.width != 8
        || p.frame_ns != 82000
        || p.probe_ns != 32000
        || p.hold_bytes != 1_000_000
        || p.reserve_percent != 20
        || !p.lanes[0].is_empty()
        || p.lanes[1].len() != 9
        || p.lanes[1].iter().any(|j| {
            j.at_ns != 0
                || j.ready_ns != 0
                || j.by_ns != 82000
                || j.serial_ns != 160
                || j.hot
                || j.after_other != 0
                || j.held_bytes != 100160
        })
    {
        return Err("control changed".into());
    }
    let mut ends = vec![];
    for (name, path) in ["Greedy", "Lead", "Fill"].iter().zip(&paths) {
        let check = witness::timer(&p, "Pipeline", 0, name, path)?;
        ends.push(check["end"].clone());
    }
    Ok(Value::Array(ends))
}

fn verify(p: &mut Plan, paths: &[Option<Schedule>; 6], old: &Value) -> Result<Value> {
    let mut fill = vec![];
    for (index, &k) in [1u64, 2, 4, 8].iter().enumerate() {
        let extra = if index == 0 { 0 } else { 64 * k };
        for j in &mut p.lanes[1] {
            j.serial_ns = 160 + 100000 / k + extra;
            j.held_bytes = 100160 + extra;
        }
        let path = witness::timer(p, "Pipeline", 0, "Fill", &paths[index])?;
        if path.is_object() && old["widths"][index]["results"][0].is_null() {
            return Err("causal rule above exact".into());
        }
        fill.push(path);
    }
    for j in &mut p.lanes[1] {
        j.ready_ns = j.at_ns + 1000;
    }
    if paths[4].is_some() != reverse::feasible(p, "Pipeline", 32000) {
        return Err("wrong delayed verdict".into());
    }
    let exact = if let Some(path) = &paths[4] {
        if path.step_ns != 32000 {
            return Err("wrong delayed step".into());
        }
        witness::check(p, "Pipeline", path, false)?
    } else {
        Value::Null
    };
    let delayed = witness::timer(p, "Pipeline", 0, "Fill", &paths[5])?;
    if delayed.is_object() && exact.is_null() {
        return Err("impossible delayed fit".into());
    }
    Ok(json!({"fill":fill,"delayed":delayed,"exact":exact}))
}

pub(super) fn run(args: &[String]) -> Result<()> {
    let [mix, calendars, base, trial, dir] = args else {
        return Err("usage: prefix-audit tie MIX PROOFS STRIPE_AUDIT TIE TIE_DIR".into());
    };
    let prior = fs::read(base)?;
    let raw = fs::read(trial)?;
    let data = fs::read(mix)?;
    let spec: Value = serde_json::from_slice(SPEC)?;
    let tests: Value = serde_json::from_slice(&raw)?;
    if sha256_hex(&data) != spec["mix_sha256"]
        || !std::str::from_utf8(SPEC_TIE)?.contains(&sha256_hex(&prior))
        || tests["schema"] != "qoredb-prefix/tie/v1"
        || tests["tie_sha256"] != sha256_hex(SPEC_TIE)
        || tests["qualification_evidence"] != false
        || tests["rows"].as_array().is_none_or(|a| a.len() != 112)
        || fs::read_dir(dir)?.count() != 112
    {
        return Err("changed tie experiment".into());
    }
    let source: Value = serde_json::from_slice(&data)?;
    let reference: Value = serde_json::from_slice(&prior)?;
    let mut rows = vec![];
    for (i, original) in reference["rows"]
        .as_array()
        .ok_or("stripe rows")?
        .iter()
        .enumerate()
    {
        let id = original["id"].as_u64().ok_or("id")? as usize;
        let name = original["family"].as_str().ok_or("family")?;
        let bytes = fs::read(Path::new(calendars).join(name).join(format!("{id}.json")))?;
        let (mut p, _): (Plan, serde::de::IgnoredAny) = serde_json::from_slice(&bytes)?;
        let proof = fs::read(Path::new(dir).join(format!("{name}-{id}.json")))?;
        if source[name]["timing"]["rows"][id]["plan_sha256"] != sha256_hex(&serde_json::to_vec(&p)?)
            || tests["rows"][i] != json!({"id":id,"family":name,"sha256":sha256_hex(&proof)})
        {
            return Err(format!("wrong input {name} {id}").into());
        }
        let mut result = verify(&mut p, &serde_json::from_slice(&proof)?, original)
            .map_err(|e| format!("{name} {id}: {e}"))?;
        result["id"] = json!(id);
        result["family"] = json!(name);
        rows.push(result);
    }
    let bulk = control(&tests["control"], &spec)?;
    println!(
        "{}",
        json!({"schema":"qoredb-prefix/tie-audit/v1","qualification_evidence":false,
        "tie_sha256":sha256_hex(SPEC_TIE),"trial_sha256":sha256_hex(&raw),"rows":rows,"bulk_only_ns":bulk})
    );
    Ok(())
}
