//! D070 Frontier cold calendars repriced with the D072 extra order rate.
use serde_json::{Value, json};
use std::collections::BTreeMap;

const CALENDARS: [&str; 7] = [
    "branch-drift",
    "clock-only",
    "dispersed",
    "grouped",
    "growth",
    "link-loss",
    "local-floor",
];

fn num(v: &Value, key: &str, message: &str) -> Result<u64, String> {
    v[key].as_u64().ok_or_else(|| message.into())
}

fn observation(value: &Value, scenario: &str) -> Result<bool, String> {
    if value["scenario"] != scenario {
        return Err("changed D070 cold scenario order".into());
    }
    let mask = num(value, "mask", "missing cold mask")?;
    let reason = value["reason"].as_str().ok_or("missing cold reason")?;
    let space = num(value, "space", "missing cold space")?;
    let available = num(value, "available", "missing cold available")?;
    let memory = num(value, "memory", "missing cold memory")?;
    let limit = num(value, "memory_limit", "missing cold memory limit")?;
    let space_fits = value["space_fits"]
        .as_bool()
        .ok_or("missing cold space fit")?;
    let memory_fits = value["memory_fits"]
        .as_bool()
        .ok_or("missing cold memory fit")?;
    if space_fits != (space <= available) || memory_fits != (memory <= limit) {
        return Err("inconsistent D070 cold observation".into());
    }
    if (mask == 0) != (reason == "none") {
        return Err("inconsistent D070 cold failure reason".into());
    }
    for key in ["queue_ms", "urgent", "week", "month"] {
        if value[key].as_u64().is_none() {
            return Err("missing D070 cold charge".into());
        }
    }
    Ok(mask == 0 && space_fits && memory_fits)
}

fn first_fit(value: &Value) -> Result<(), String> {
    if value["pct"].as_u64() != Some(297) || value["fits"].as_bool() != Some(true) {
        return Err("changed D070 297% first fit".into());
    }
    let observations = value["observations"]
        .as_array()
        .ok_or("missing D070 first-fit calendar")?;
    if observations.len() != 7 {
        return Err("lost D070 first-fit calendar row".into());
    }
    for (index, item) in observations.iter().enumerate() {
        if !observation(item, CALENDARS[index])? {
            return Err("D070 first-fit calendar failed".into());
        }
    }
    Ok(())
}

fn witness(value: &Value, kind: &str, pct: u64) -> Result<Vec<String>, String> {
    if value["kind"] != kind
        || value["pct"].as_u64() != Some(pct)
        || value["fits"].as_bool() != Some(false)
    {
        return Err("changed D070 failure witness".into());
    }
    let observations = value["observations"]
        .as_array()
        .ok_or("missing D070 failure calendar")?;
    if observations.len() != 7 {
        return Err("lost D070 failure calendar row".into());
    }
    let mut failed = Vec::new();
    let mut first = None;
    for (index, item) in observations.iter().enumerate() {
        let pass = observation(item, CALENDARS[index])?;
        if !pass {
            if first.is_none() {
                first = Some((index, item));
            }
            failed.push(json!(CALENDARS[index]));
        }
    }
    if failed.is_empty() || value["failed_scenarios"] != json!(failed) {
        return Err("changed D070 failure scenario list".into());
    }
    let (index, item) = first.ok_or("missing D070 first failure")?;
    if value["scenario_index"].as_u64() != Some(index as u64)
        || value["scenario"] != json!(CALENDARS[index])
        || value["mask"] != item["mask"]
        || value["reason"] != item["reason"]
    {
        return Err("changed D070 failure witness".into());
    }
    Ok(failed
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect())
}

fn parse_point(point: &Value, link_fits: bool) -> Result<Option<u64>, String> {
    if point["fits"].as_bool() != Some(link_fits) {
        return Err("mixed D070 cold point fits".into());
    }
    if link_fits {
        first_fit(&point["first_fit"])?;
        witness(&point["witness"], "preceding_failure", 296)?;
        Ok(Some(297))
    } else {
        if !point["first_fit"].is_null() {
            return Err("failed cold point carries first fit".into());
        }
        witness(&point["witness"], "max_cap_failure", 300)?;
        Ok(None)
    }
}

fn parse_report(value: &Value, expected: &Value) -> Result<usize, String> {
    let mut checks = 0usize;
    macro_rules! ck {
        ($cond:expr, $($msg:tt)*) => {{
            checks += 1;
            if !($cond) { return Err(format!($($msg)*)); }
        }};
    }
    for key in [
        "schema",
        "projection",
        "projection_kind",
        "per",
        "hot",
        "stock",
        "space",
        "audit",
        "repair",
        "order",
        "search",
        "no_retirement",
        "fits",
        "order_extra",
        "base_order",
        "inherited_hot_cap",
        "two_extent_bytes",
        "hot_cap_fits",
        "calendars",
        "same_fits_across_calendars_and_losses",
    ] {
        ck!(
            value.get(key) == expected.get(key),
            "cold report field {key}"
        );
    }
    ck!(
        value["prices_sha256"]
            == "4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322",
        "cold report D063 pin"
    );
    for key in [
        "qualification_evidence",
        "representative",
        "hardware_verified",
        "deployment_authorized",
    ] {
        ck!(value[key] == json!(false), "cold report flag {key}");
    }
    ck!(
        value["limits"].as_array().is_some_and(|l| l.len() == 4),
        "cold report limits"
    );
    let links = value["links"]
        .as_array()
        .ok_or("missing cold report links")?;
    ck!(links.len() == 2, "cold report link count");
    for (li, (g, route, service, fits, failed)) in [
        (50u64, "one-cycle", 6u64, false, vec!["growth"]),
        (100, "two-fixed", 7, true, vec![]),
    ]
    .into_iter()
    .enumerate()
    {
        let link = links.get(li).ok_or("missing cold link")?;
        ck!(
            link["g"].as_u64() == Some(g)
                && link["route"] == json!(route)
                && link["service"].as_u64() == Some(service)
                && link["fits"] == json!(fits),
            "cold report link {li}"
        );
        let points = link["points"].as_array().ok_or("missing cold points")?;
        ck!(points.len() == 3, "cold report point count");
        for (pi, (owners, lanes)) in [(2u64, 11u64), (3, 8), (6, 4)].into_iter().enumerate() {
            let point = points.get(pi).ok_or("missing cold point")?;
            ck!(
                point["owners"].as_u64() == Some(owners) && point["lanes"].as_u64() == Some(lanes),
                "cold point allocation {li}:{pi}"
            );
            let first_pct = parse_point(point, fits)?;
            ck!(
                point["first_pct"].as_u64() == first_pct,
                "cold point first pct {li}:{pi}"
            );
            if !fits {
                let obs = point["witness"]["failed_scenarios"]
                    .as_array()
                    .ok_or("missing failed scenarios")?;
                let names: Vec<&str> = obs.iter().filter_map(Value::as_str).collect();
                ck!(names == failed, "cold growth failure list");
            }
            checks += 1;
        }
    }
    Ok(checks)
}

pub(super) fn cold_link_fits(cold: &Value) -> Result<BTreeMap<u64, bool>, String> {
    let links = cold["links"].as_array().ok_or("missing cold meta links")?;
    let mut out = BTreeMap::new();
    for link in links {
        let g = link["g"].as_u64().ok_or("missing cold link g")?;
        if !matches!(g, 50 | 100) {
            return Err("unknown cold link".into());
        }
        out.insert(g, link["fits"].as_bool().ok_or("missing cold link fit")?);
    }
    if out.len() != 2 {
        return Err("changed cold link count".into());
    }
    Ok(out)
}

pub(super) fn validate_cold(cold: &Value) -> Result<usize, String> {
    let mut checks = 0usize;
    macro_rules! ck {
        ($cond:expr, $($msg:tt)*) => {{
            checks += 1;
            if !($cond) { return Err(format!($($msg)*)); }
        }};
    }
    let projection = 81_920u128;
    let ledger_cap = 49_152u128;
    let decisions = 12_563u128;
    let day = 86_400u128;
    let week = 604_800u128;
    let month = 2_592_000u128;
    let per = (projection + ledger_cap).div_ceil(2) * decisions;
    let hot = 3 * per;
    let stock = hot * day;
    let space = (stock * 2 * 100).div_ceil(80);
    let audit = stock.div_ceil(month);
    let repair = (per * day).div_ceil(week);
    let base_order = 573_287_379u128 + repair;
    let order_extra = 31_232u128 * decisions;
    let order = base_order + order_extra;
    let search = 835_584_000u64;
    ck!(per == 823_328_768, "independent cold per");
    ck!(hot == 2_469_986_304, "independent cold hot");
    ck!(stock == 213_406_816_665_600, "independent cold stock");
    ck!(space == 533_517_041_664_000, "independent cold space");
    ck!(audit == 82_332_877, "independent cold audit");
    ck!(repair == 117_618_396, "independent cold repair");
    ck!(base_order == 690_905_775, "independent cold base order");
    ck!(order_extra == 392_367_616, "independent order extra");
    ck!(order == 1_083_273_391, "independent cold order");
    let bytes = (projection + ledger_cap).div_ceil(2) * 3;
    let useful = 9_440u128;
    let limit = useful * 16;
    let no_retirement = json!({
        "bytes_per_decision": bytes,
        "useful_bytes": useful,
        "ratio_floor": bytes / useful,
        "ratio_ceil": bytes.div_ceil(useful),
        "ratio_ppm": (bytes * 1_000_000).div_ceil(useful),
        "limit_multiple": 16,
        "limit_bytes_per_decision": limit,
        "within_16x_limit": bytes <= limit,
    });
    let expected_report = json!({
        "schema": "qoredb-goals/upstream-lifecycle/v1",
        "projection": projection,
        "projection_kind": "frontier",
        "per": per,
        "hot": hot,
        "stock": stock,
        "space": space,
        "audit": audit,
        "repair": repair,
        "order": order,
        "search": search,
        "no_retirement": no_retirement,
        "fits": true,
        "order_extra": order_extra,
        "base_order": base_order,
        "inherited_hot_cap": 65_536,
        "two_extent_bytes": 61_440,
        "hot_cap_fits": true,
        "calendars": CALENDARS,
        "same_fits_across_calendars_and_losses": true,
    });
    let expected_links = json!([
        {
            "g": 50, "route": "one-cycle", "service": 6, "fits": false,
            "allocations": [[2, 11], [3, 8], [6, 4]], "first_pct": null,
            "failure_pct": 300, "failed_scenarios": ["growth"],
        },
        {
            "g": 100, "route": "two-fixed", "service": 7, "fits": true,
            "allocations": [[2, 11], [3, 8], [6, 4]], "first_pct": 297,
            "failure_pct": 296, "failed_scenarios": [],
        },
    ]);
    let expected_meta = json!({
        "schema": "qoredb-goals/upstream-lifecycle/v1",
        "source": "D070 Frontier projection=81920 repriced order",
        "projection": projection,
        "projection_kind": "frontier",
        "per": per,
        "hot": hot,
        "stock": stock,
        "space": space,
        "audit": audit,
        "repair": repair,
        "order": order,
        "order_extra": order_extra,
        "search": search,
        "links": expected_links,
        "no_retirement": no_retirement,
        "fits": true,
        "all_links_fit": false,
        "link_fits": {"50": false, "100": true},
        "calendars": 7,
        "same_fits_across_calendars_and_losses": true,
        "inherited_hot_cap": 65_536,
        "two_extent_bytes": 61_440,
        "hot_cap_fits": true,
        "hot_retirement_claimed": false,
        "budget_charged_in_full": true,
    });
    for key in [
        "schema",
        "source",
        "projection",
        "projection_kind",
        "per",
        "hot",
        "stock",
        "space",
        "audit",
        "repair",
        "order",
        "order_extra",
        "search",
        "links",
        "no_retirement",
        "fits",
        "all_links_fit",
        "link_fits",
        "calendars",
        "same_fits_across_calendars_and_losses",
        "inherited_hot_cap",
        "two_extent_bytes",
        "hot_cap_fits",
        "hot_retirement_claimed",
        "budget_charged_in_full",
    ] {
        ck!(
            cold.get(key) == expected_meta.get(key),
            "cold meta field {key}"
        );
    }
    let report = cold.get("report").ok_or("missing cold report")?;
    checks += parse_report(report, &expected_report)?;
    Ok(checks)
}
