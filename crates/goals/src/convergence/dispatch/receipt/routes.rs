use super::super::super::{Result, check, invalid};
use super::{array_at, u64_at};
use serde_json::{Map, Value, json};

#[derive(Clone)]
struct RouteRow {
    route: String,
    priority: String,
    points: Vec<[u64; 3]>,
}

fn service_index(uv: &Value, case: &str, shared: Option<u64>) -> Result<usize> {
    let services = array_at(uv, "services", "missing upstream services")?;
    let mut found = None;
    for (index, service) in services.iter().enumerate() {
        let case_matches = service["case"] == json!(case);
        let shared_matches = match shared {
            Some(gbps) => service["shared_gbps"] == json!(gbps),
            None => service["shared_gbps"].is_null(),
        };
        if case_matches && shared_matches {
            check(found.is_none(), "duplicate upstream service")?;
            found = Some(index);
        }
    }
    found.ok_or_else(|| invalid("missing upstream service"))
}

fn summary_entry(uv: &Value, case: &str, gbps: u64) -> Result<Value> {
    let entries = array_at(&uv["summary"], "prices", "missing summary prices")?;
    let mut found = None;
    for entry in entries {
        if entry["case"] == json!(case) && entry["gbps"] == json!(gbps) {
            check(found.is_none(), "duplicate summary price")?;
            found = Some(entry);
        }
    }
    let entry = found.ok_or_else(|| invalid("missing summary price"))?;
    Ok(json!({
        "service": entry["service"],
        "case": entry["case"],
        "gbps": entry["gbps"],
        "cold_fits": entry["cold_fits"],
        "frontier": entry["frontier"],
        "recorded_device_ns": entry["recorded_device_ns"],
        "submitted_device_ns": entry["submitted_device_ns"],
        "recorded_at_probe": entry["recorded_at_probe"],
        "submitted_at_probe": entry["submitted_at_probe"],
    }))
}

fn route_rows(uv: &Value, service: usize, fp: &Value) -> Result<Vec<RouteRow>> {
    let services = array_at(uv, "services", "missing upstream services")?;
    let max_cap = u64_at(fp, "max_capacity_pct", "missing capacity menu")?;
    let max_owners = u64_at(fp, "max_owners_per_2pb", "missing owner menu")?;
    let lanes = array_at(fp, "lanes", "missing width menu")?
        .iter()
        .map(|value| value.as_u64().ok_or_else(|| invalid("invalid width menu")))
        .collect::<Result<Vec<_>>>()?;
    let rows = array_at(uv, "prices", "missing upstream prices")?;
    let mut out = Vec::new();
    for row in rows {
        let route = row["route"]
            .as_str()
            .ok_or_else(|| invalid("missing upstream route"))?;
        let priority = row["priority"]
            .as_str()
            .ok_or_else(|| invalid("missing upstream priority"))?;
        let bands = array_at(row, "bands", "missing upstream bands")?;
        check(bands.len() == services.len(), "changed upstream band count")?;
        for (index, band) in bands.iter().enumerate() {
            check(
                band["service"] == json!(index),
                "changed upstream band service",
            )?;
        }
        let minima = array_at(&bands[service], "minima", "missing cold minima")?;
        let mut points = Vec::new();
        for point in minima {
            let triple = point
                .as_array()
                .filter(|values| values.len() == 3)
                .ok_or_else(|| invalid("malformed cold point"))?;
            let cap = triple[0]
                .as_u64()
                .ok_or_else(|| invalid("bad cold provision"))?;
            let owners = triple[1]
                .as_u64()
                .ok_or_else(|| invalid("bad cold owner count"))?;
            let width = triple[2]
                .as_u64()
                .ok_or_else(|| invalid("bad cold width"))?;
            check(
                (100..=max_cap).contains(&cap)
                    && (1..=max_owners).contains(&owners)
                    && lanes.contains(&width),
                "cold point outside menu",
            )?;
            points.push([cap, owners, width]);
        }
        let before = points.len();
        points.sort_unstable();
        points.dedup();
        check(before == points.len(), "duplicate cold point")?;
        if !points.is_empty() {
            out.push(RouteRow {
                route: route.to_string(),
                priority: priority.to_string(),
                points,
            });
        }
    }
    Ok(out)
}

fn pareto(mut points: Vec<[u64; 3]>) -> Vec<[u64; 3]> {
    points.sort_unstable();
    points.dedup();
    let mut out: Vec<[u64; 3]> = Vec::new();
    for point in points {
        if !out
            .iter()
            .any(|prior| prior[1] <= point[1] && prior[2] <= point[2])
        {
            out.push(point);
        }
    }
    out
}

fn checked_routes(uv: &Value, case: &str, gbps: u64, fp: &Value) -> Result<(Vec<RouteRow>, Value)> {
    let service = service_index(uv, case, if case == "separate" { None } else { Some(gbps) })?;
    let entry = summary_entry(uv, case, gbps)?;
    check(entry["service"] == json!(service), "service link mismatch")?;
    let rows = route_rows(uv, service, fp)?;
    let designs = rows
        .iter()
        .map(|row| format!("{}:{}", row.route, row.priority))
        .collect::<Vec<_>>();
    check(
        entry["cold_fits"] == json!(designs),
        "changed cold fit list",
    )?;
    let points = rows
        .iter()
        .flat_map(|row| row.points.iter().copied())
        .collect::<Vec<_>>();
    check(
        entry["frontier"] == json!(pareto(points)),
        "changed cold frontier",
    )?;
    Ok((rows, entry))
}

fn route_view(row: &RouteRow) -> Result<Value> {
    check(!row.points.is_empty(), "empty route view")?;
    let points = &row.points;
    let min_provision = points.iter().map(|p| p[0]).min().unwrap_or(0);
    let min_owners = points.iter().map(|p| p[1]).min().unwrap_or(0);
    let min_width = points.iter().map(|p| p[2]).min().unwrap_or(0);
    Ok(json!({
        "route": row.route,
        "priority": row.priority,
        "frontier": points,
        "min_point": points[0],
        "min_provision_pct": min_provision,
        "min_owners_per_2pb": min_owners,
        "min_lanes": min_width,
    }))
}

pub(in crate::convergence::dispatch) fn upstream_clock(uv: &Value, gbps: u64) -> Result<Value> {
    let clocks = array_at(uv, "clocks", "missing upstream clocks")?;
    let mut found = None;
    for clock in clocks {
        if clock["gbps"] == json!(gbps) {
            check(found.is_none(), "duplicate upstream clock")?;
            found = Some(clock);
        }
    }
    let clock = found.ok_or_else(|| invalid("missing upstream clock"))?;
    let limit = |value: &Value| {
        json!({
            "binding": value["binding"],
            "budget_ns": value["budget_ns"],
            "max_ns": value["max_ns"],
            "next_ns": value["next_ns"],
            "next_used_ns": value["next_used_ns"],
            "probe": value["probe"],
            "two_force_ns": value["two_force_ns"],
        })
    };
    Ok(json!({
        "gbps": gbps,
        "min_prefix": clock["min_prefix"],
        "schedules_at_probe": clock["schedules_at_probe"],
        "recorded": limit(&clock["recorded"]),
        "submitted": limit(&clock["submitted"]),
    }))
}

pub(in crate::convergence::dispatch) fn controls(fp: &Value, uv: &Value) -> Result<Value> {
    let mut shared = Map::new();
    let mut separate = Map::new();
    let mut governing = Map::new();
    let mut direct_separate = Vec::new();
    for gbps in [50u64, 100] {
        let (separate_rows, separate_entry) = checked_routes(uv, "separate", gbps, fp)?;
        separate.insert(gbps.to_string(), separate_entry);
        if gbps == 50 {
            let direct = separate_rows
                .iter()
                .filter(|row| row.route == "direct")
                .collect::<Vec<_>>();
            check(
                direct.len() == 2
                    && direct.iter().any(|row| row.priority == "foreground")
                    && direct.iter().any(|row| row.priority == "recovery"),
                "missing direct separate priorities",
            )?;
            direct_separate = direct
                .iter()
                .map(|row| route_view(row))
                .collect::<Result<Vec<_>>>()?;
        }
        let (shared_rows, shared_entry) = checked_routes(uv, "shared", gbps, fp)?;
        shared.insert(gbps.to_string(), shared_entry);
        check(
            shared_rows.iter().all(|row| row.route != "direct"),
            "direct earned a shared cold fit",
        )?;
        let route = if gbps == 50 { "one-cycle" } else { "two-fixed" };
        let chosen = shared_rows
            .iter()
            .filter(|row| row.route == route)
            .collect::<Vec<_>>();
        check(
            chosen.len() == 2
                && chosen.iter().any(|row| row.priority == "foreground")
                && chosen.iter().any(|row| row.priority == "recovery"),
            "missing governing control priorities",
        )?;
        let views = chosen
            .iter()
            .map(|row| route_view(row))
            .collect::<Result<Vec<_>>>()?;
        governing.insert(
            gbps.to_string(),
            json!({"route": route, "service": "shared", "gbps": gbps, "routes": views}),
        );
    }
    let (_, common_cut) = checked_routes(uv, "common-cut", 100, fp)?;
    let (_, compute) = checked_routes(uv, "compute", 100, fp)?;
    Ok(json!({
        "governing": governing,
        "shared": shared,
        "separate": separate,
        "direct_separate": direct_separate,
        "direct_shared_50_100": {"50": false, "100": false},
        "common_cut": {"100": common_cut},
        "compute": {"100": compute},
    }))
}

pub(in crate::convergence::dispatch) fn scenario_controls(
    fp: &Value,
    uv: &Value,
    gbps: u64,
) -> Result<Value> {
    let (rows, _) = checked_routes(uv, "shared", gbps, fp)?;
    let eligible = rows.iter().map(route_view).collect::<Result<Vec<_>>>()?;
    let route = if gbps == 50 { "one-cycle" } else { "two-fixed" };
    let chosen = rows
        .iter()
        .filter(|row| row.route == route)
        .collect::<Vec<_>>();
    check(
        chosen.len() == 2
            && chosen.iter().any(|row| row.priority == "foreground")
            && chosen.iter().any(|row| row.priority == "recovery"),
        "missing scenario governing control",
    )?;
    let governing = chosen
        .iter()
        .map(|row| route_view(row))
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({
        "eligible_routes": eligible,
        "governing_control": {
            "route": route,
            "service": "shared",
            "gbps": gbps,
            "routes": governing
        }
    }))
}
