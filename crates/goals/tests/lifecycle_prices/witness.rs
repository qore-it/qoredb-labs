use super::*;

pub(super) fn validate_obs(v: &mut V, o: &Value, ctx: &str) -> Result<(String, bool), String> {
    let name = s(o, "scenario")?;
    let mask = u(o, "mask")?;
    let space_fits = b(o, "space_fits")?;
    let memory_fits = b(o, "memory_fits")?;
    for k in ["queue_ms", "urgent", "week", "month"] {
        u(o, k)?;
    }
    ck!(
        v,
        SCENARIOS.contains(&name.as_str()),
        "{ctx} unknown scenario"
    );
    ck!(
        v,
        space_fits == (u(o, "space")? <= u(o, "available")?),
        "{ctx} space_fits"
    );
    ck!(
        v,
        memory_fits == (u(o, "memory")? <= u(o, "memory_limit")?),
        "{ctx} memory_fits"
    );
    ck!(
        v,
        (mask == 0) == (s(o, "reason")? == "none"),
        "{ctx} reason/mask mismatch"
    );
    ck!(
        v,
        (space_fits && memory_fits) || mask & MASK_STOCK != 0,
        "{ctx} unreported stock overflow"
    );
    Ok((name, mask == 0 && space_fits && memory_fits))
}

pub(super) fn validate_witness(
    v: &mut V,
    w: &Value,
    kind: &str,
    pct: u64,
    idx: usize,
) -> Result<(Vec<(String, bool)>, u64), String> {
    ck!(v, s(w, "kind")? == kind, "cold {idx} witness kind");
    let wpct = u(w, "pct")?;
    ck!(v, wpct == pct, "cold {idx} witness pct");
    ck!(v, !b(w, "fits")?, "cold {idx} witness fits");
    let obs = arr(w, "observations")?;
    ck!(
        v,
        obs.len() == SCENARIOS.len(),
        "cold {idx} witness observations"
    );
    let mut verdicts = Vec::new();
    let mut failed = Vec::new();
    for (oi, o) in obs.iter().enumerate() {
        let info = validate_obs(v, o, &format!("cold {idx} witness {oi}"))?;
        ck!(
            v,
            info.0 == SCENARIOS[oi],
            "cold {idx} witness scenario order"
        );
        if !info.1 {
            failed.push(info.0.clone());
        }
        verdicts.push(info);
    }
    ck!(
        v,
        w["failed_scenarios"] == serde_json::json!(failed),
        "cold {idx} witness failed_scenarios"
    );
    let first = verdicts
        .iter()
        .position(|(_, pass)| !*pass)
        .ok_or("witness has no failing scenario")?;
    ck!(
        v,
        u(w, "scenario_index")? as usize == first,
        "cold {idx} witness scenario_index"
    );
    ck!(
        v,
        s(w, "scenario")? == verdicts[first].0,
        "cold {idx} witness scenario"
    );
    ck!(
        v,
        u(w, "mask")? == u(&obs[first], "mask")?,
        "cold {idx} witness mask"
    );
    ck!(
        v,
        s(w, "reason")? == s(&obs[first], "reason")?,
        "cold {idx} witness reason"
    );
    ck!(v, u(w, "mask")? != 0, "cold {idx} witness zero mask");
    Ok((verdicts, wpct))
}
