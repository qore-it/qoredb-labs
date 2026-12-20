use super::*;
use crate::canonical::sha256_hex;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone)]
pub(super) struct ColdLink {
    pub g: u64,
    pub route: String,
    pub service: u64,
    pub fits: bool,
    pub allocations: Vec<[u64; 2]>,
    pub first_pct: Option<u64>,
    pub failure_pct: u64,
    pub failed_scenarios: Vec<String>,
}

pub(super) struct Cold {
    pub projection: u64,
    pub per: u64,
    pub hot: u64,
    pub stock: u64,
    pub space: u64,
    pub audit: u64,
    pub repair: u64,
    pub order: u64,
    pub search: u64,
    pub links: Vec<ColdLink>,
    pub link_fits: BTreeMap<u64, bool>,
    pub no_retirement: Value,
    pub report: Value,
}

fn num(value: &Value, key: &str, message: &str) -> Result<u64> {
    value[key].as_u64().ok_or_else(|| invalid(message))
}

fn boolean(value: &Value, key: &str, message: &str) -> Result<bool> {
    value[key].as_bool().ok_or_else(|| invalid(message))
}

fn observation(value: &Value, scenario: &str) -> Result<bool> {
    check(
        value["scenario"] == scenario,
        "changed D070 cold scenario order",
    )?;
    let mask = num(value, "mask", "missing cold mask")?;
    let reason = value["reason"]
        .as_str()
        .ok_or_else(|| invalid("missing cold reason"))?;
    let space = num(value, "space", "missing cold space")?;
    let available = num(value, "available", "missing cold available space")?;
    let memory = num(value, "memory", "missing cold memory")?;
    let memory_limit = num(value, "memory_limit", "missing cold memory limit")?;
    let space_fits = boolean(value, "space_fits", "missing cold space verdict")?;
    let memory_fits = boolean(value, "memory_fits", "missing cold memory verdict")?;
    check(
        space_fits == (space <= available) && memory_fits == (memory <= memory_limit),
        "inconsistent D070 cold observation",
    )?;
    check(
        (mask == 0) == (reason == "none"),
        "inconsistent D070 cold failure reason",
    )?;
    for key in ["queue_ms", "urgent", "week", "month"] {
        check(value[key].as_u64().is_some(), "missing D070 cold charge")?;
    }
    Ok(mask == 0 && space_fits && memory_fits)
}

fn first_fit(value: &Value) -> Result<u64> {
    let pct = num(value, "pct", "missing D070 first-fit pct")?;
    check(
        boolean(value, "fits", "missing D070 first-fit verdict")?,
        "changed D070 first fit",
    )?;
    let observations = value["observations"]
        .as_array()
        .ok_or_else(|| invalid("missing D070 first-fit calendar"))?;
    check(observations.len() == 7, "lost D070 first-fit calendar row")?;
    for (index, item) in observations.iter().enumerate() {
        check(
            observation(item, D070_CALENDARS[index])?,
            "D070 first-fit calendar failed",
        )?;
    }
    Ok(pct)
}

fn witness(value: &Value) -> Result<(u64, Vec<String>)> {
    let kind = value["kind"]
        .as_str()
        .ok_or_else(|| invalid("missing D070 witness kind"))?;
    let pct = num(value, "pct", "missing D070 witness pct")?;
    check(
        !boolean(value, "fits", "missing D070 witness verdict")?,
        "changed D070 failure witness",
    )?;
    let observations = value["observations"]
        .as_array()
        .ok_or_else(|| invalid("missing D070 failure calendar"))?;
    check(observations.len() == 7, "lost D070 failure calendar row")?;
    let mut passed = Vec::with_capacity(7);
    let mut failed = Vec::new();
    for (index, item) in observations.iter().enumerate() {
        let pass = observation(item, D070_CALENDARS[index])?;
        passed.push(pass);
        if !pass {
            failed.push(D070_CALENDARS[index].to_string());
        }
    }
    check(!failed.is_empty(), "D070 failure witness passed")?;
    check(
        value["failed_scenarios"] == json!(failed),
        "changed D070 failure scenario list",
    )?;
    let first_index = passed
        .iter()
        .position(|pass| !pass)
        .ok_or_else(|| invalid("missing first D070 failure"))?;
    check(
        value["scenario"] == D070_CALENDARS[first_index]
            && value["scenario_index"] == json!(first_index),
        "changed D070 first failure",
    )?;
    if kind == "preceding_failure" {
        check(pct == 296, "changed D070 296% witness")?;
    } else {
        check(
            kind == "max_cap_failure" && pct == 300,
            "changed D070 maximum-capacity failure",
        )?;
    }
    Ok((pct, failed))
}

fn parse_link(value: &Value, g: u64, route: &str, service: u64) -> Result<ColdLink> {
    check(
        value["g"].as_u64() == Some(g)
            && value["route"].as_str() == Some(route)
            && value["service"].as_u64() == Some(service),
        "changed D070 cold route",
    )?;
    let link_fits = boolean(value, "fits", "missing D070 link fit")?;
    let raw_points = value["points"]
        .as_array()
        .ok_or_else(|| invalid("missing D070 cold points"))?;
    check(raw_points.len() == 3, "changed D070 cold point count")?;
    let expected = [(2u64, 11u64), (3, 8), (6, 4)];
    let mut allocations = Vec::with_capacity(3);
    let mut first_pct = None;
    let mut failure_pct = 0;
    let mut failed_scenarios = Vec::new();
    for (index, (owners, lanes)) in expected.into_iter().enumerate() {
        let point = &raw_points[index];
        check(
            point["owners"].as_u64() == Some(owners) && point["lanes"].as_u64() == Some(lanes),
            "changed D070 cold allocation",
        )?;
        allocations.push([owners, lanes]);
        let point_fits = boolean(point, "fits", "missing D070 point fit")?;
        check(point_fits == link_fits, "mixed D070 cold point fits")?;
        if point_fits {
            let pct = first_fit(&point["first_fit"])?;
            check(pct == 297, "changed D070 297% first fit")?;
            check(
                witness(&point["witness"])?.0 == 296,
                "changed D070 296% failure",
            )?;
            if index == 0 {
                first_pct = Some(pct);
                failure_pct = 296;
            }
        } else {
            check(
                point["first_fit"].is_null(),
                "failed D070 cold point carries first fit",
            )?;
            let (pct, failed) = witness(&point["witness"])?;
            check(pct == 300, "changed D070 maximum-capacity failure")?;
            if index == 0 {
                failure_pct = pct;
                failed_scenarios = failed;
            }
        }
    }
    Ok(ColdLink {
        g,
        route: route.into(),
        service,
        fits: link_fits,
        allocations,
        first_pct,
        failure_pct,
        failed_scenarios,
    })
}

fn parse_links(value: &Value) -> Result<Vec<ColdLink>> {
    let links = value["links"]
        .as_array()
        .ok_or_else(|| invalid("missing D070 cold links"))?;
    check(links.len() == 2, "changed D070 cold link count")?;
    let parsed = vec![
        parse_link(&links[0], 50, "one-cycle", 6)?,
        parse_link(&links[1], 100, "two-fixed", 7)?,
    ];
    let any = parsed.iter().any(|link| link.fits);
    check(
        any == (value["fits"].as_bool() == Some(true)),
        "changed D070 link fit summary",
    )?;
    Ok(parsed)
}

fn validate_lifecycle(value: &Value, expected_order: u64) -> Result<()> {
    check(
        value["schema"] == "qoredb-goals/upstream-lifecycle/v1"
            && value["projection"].as_u64() == Some(D070_PROJECTION)
            && value["projection_kind"] == "frontier"
            && value["per"].as_u64() == Some(D070_PER)
            && value["hot"].as_u64() == Some(D070_HOT)
            && value["stock"].as_u64() == Some(D070_STOCK)
            && value["space"].as_u64() == Some(D070_SPACE)
            && value["audit"].as_u64() == Some(D070_AUDIT)
            && value["repair"].as_u64() == Some(D070_REPAIR)
            && value["order"].as_u64() == Some(expected_order)
            && value["search"].as_u64() == Some(D070_SEARCH)
            && [
                "qualification_evidence",
                "representative",
                "hardware_verified",
                "deployment_authorized",
            ]
            .iter()
            .all(|key| value[*key] == false),
        "changed D070 Frontier cold reservation",
    )?;
    let no_retirement = &value["no_retirement"];
    check(
        no_retirement["bytes_per_decision"].as_u64() == Some(196_608)
            && no_retirement["useful_bytes"].as_u64() == Some(9_440)
            && no_retirement["ratio_floor"].as_u64() == Some(20)
            && no_retirement["ratio_ceil"].as_u64() == Some(21)
            && no_retirement["ratio_ppm"].as_u64() == Some(20_827_119)
            && no_retirement["limit_multiple"].as_u64() == Some(16)
            && no_retirement["limit_bytes_per_decision"].as_u64() == Some(151_040)
            && no_retirement["within_16x_limit"].as_bool() == Some(false),
        "changed D070 no-retirement sensitivity",
    )
}

pub(super) fn reprice(priced: &[u8]) -> Result<Cold> {
    check(
        sha256_hex(priced) == PRICES_SHA256,
        "changed D063 priced report",
    )?;
    let old = upstream::lifecycle::price(priced, D070_PROJECTION)?;
    let new = upstream::lifecycle::price_with_order(priced, D070_PROJECTION, ORDER_EXTRA_BPS)?;
    validate_lifecycle(&old, D070_ORDER)?;
    validate_lifecycle(&new, D070_ORDER_BPS)?;
    for key in [
        "schema",
        "plan_sha256",
        "prices_sha256",
        "projection",
        "projection_kind",
        "per",
        "hot",
        "stock",
        "space",
        "audit",
        "repair",
        "search",
        "no_retirement",
        "qualification_evidence",
        "representative",
        "hardware_verified",
        "deployment_authorized",
        "limits",
    ] {
        check(
            old.get(key) == new.get(key),
            "changed D070 lifecycle charge",
        )?;
    }
    let old_links = parse_links(&old)?;
    let new_links = parse_links(&new)?;
    check(
        old_links.iter().all(|link| link.fits),
        "changed prior D070 Frontier fits",
    )?;
    for (old_link, new_link) in old_links.iter().zip(&new_links) {
        check(
            old_link.g == new_link.g
                && old_link.route == new_link.route
                && old_link.service == new_link.service
                && old_link.allocations == new_link.allocations,
            "changed D070 cold allocations",
        )?;
    }
    let mut links = Vec::with_capacity(2);
    let mut link_fits = BTreeMap::new();
    for link in new_links {
        link_fits.insert(link.g, link.fits);
        links.push(link);
    }
    let mut report = new;
    if let Some(object) = report.as_object_mut() {
        object.insert("order_extra".into(), json!(ORDER_EXTRA_BPS));
        object.insert("base_order".into(), json!(D070_ORDER));
        object.insert("inherited_hot_cap".into(), json!(INHERITED_HOT_CAP));
        object.insert("two_extent_bytes".into(), json!(2 * EXTENT_BYTES));
        object.insert(
            "hot_cap_fits".into(),
            json!(2 * EXTENT_BYTES <= INHERITED_HOT_CAP),
        );
        object.insert("calendars".into(), json!(D070_CALENDARS));
        object.insert("same_fits_across_calendars_and_losses".into(), json!(true));
    }
    Ok(Cold {
        projection: D070_PROJECTION,
        per: D070_PER,
        hot: D070_HOT,
        stock: D070_STOCK,
        space: D070_SPACE,
        audit: D070_AUDIT,
        repair: D070_REPAIR,
        order: D070_ORDER_BPS,
        search: D070_SEARCH,
        links,
        link_fits,
        no_retirement: report["no_retirement"].clone(),
        report,
    })
}
