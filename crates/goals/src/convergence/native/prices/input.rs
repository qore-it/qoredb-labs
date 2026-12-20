use super::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Deserialize)]
pub(super) struct Row {
    pub label: String,
    pub g: u64,
    pub pending: bool,
    pub late: bool,
    pub budget: u64,
    pub count: u64,
    pub checks: u64,
    pub turns: u64,
    pub caller: u64,
    pub local: u64,
    pub work: u64,
    pub online: u64,
    pub extra: u64,
    pub auth_ns: u64,
    pub wire_ns: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct GridPoint {
    pub check_ns: u64,
    pub write_ns: u64,
    pub bytes_ns: u64,
    pub flight_ns: u64,
}

pub(super) struct CaseData {
    pub early: Vec<Row>,
    pub late: Vec<Row>,
    pub points: Vec<GridPoint>,
}

pub(super) struct LayoutData {
    pub cases: BTreeMap<(u64, bool), CaseData>,
}

#[derive(Clone)]
pub(super) struct ColdLink {
    pub g: u64,
    pub route: String,
    pub service: u64,
    pub fits: bool,
    pub allocations: Vec<[u64; 2]>,
    pub first_pct: u64,
    pub failure_pct: u64,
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
}

fn num(value: &Value, key: &str, message: &str) -> Result<u64> {
    value[key].as_u64().ok_or_else(|| invalid(message))
}

fn boolean(value: &Value, key: &str, message: &str) -> Result<bool> {
    value[key].as_bool().ok_or_else(|| invalid(message))
}

fn grid_points() -> Result<BTreeSet<GridPoint>> {
    let mut points = BTreeSet::new();
    for check_ns in CHECK_NS {
        for write_ns in WRITE_NS {
            for bytes_ns in BYTES_NS {
                for flight_ns in FLIGHT_NS {
                    points.insert(GridPoint {
                        check_ns,
                        write_ns,
                        bytes_ns,
                        flight_ns,
                    });
                }
            }
        }
    }
    check(points.len() == 144, "changed price axis menu")?;
    Ok(points)
}

pub(super) fn parse_layout(layout: &Value) -> Result<LayoutData> {
    check(
        layout["schema"] == "qoredb-goals/layout-space/v1",
        "wrong D069 layout schema",
    )?;
    let raw_rows = layout["rows"]
        .as_array()
        .ok_or_else(|| invalid("missing D069 rows"))?;
    let raw_cells = layout["cells"]
        .as_array()
        .ok_or_else(|| invalid("missing D069 cells"))?;
    check(
        raw_rows.len() == 896 && raw_cells.len() == 9216,
        "changed D069 layout cardinality",
    )?;

    let mut row_groups: BTreeMap<(u64, bool, bool), Vec<Row>> = BTreeMap::new();
    for value in raw_rows {
        if value["arm"] == "base" && value["path"] == "view" {
            let row: Row = serde_json::from_value(value.clone())?;
            check(
                matches!(row.g, 50 | 100)
                    && row.count > 0
                    && row.budget > 0
                    && !row.label.is_empty()
                    && Some(row.turns) == row.checks.checked_add(3),
                "invalid D069 Base/View row",
            )?;
            row_groups
                .entry((row.g, row.pending, row.late))
                .or_default()
                .push(row);
        }
    }
    check(
        row_groups.len() == 8 && row_groups.values().all(|rows| rows.len() == 14),
        "changed D069 Base/View row cardinality",
    )?;
    let total_rows = row_groups.values().map(Vec::len).sum::<usize>();
    check(total_rows == 112, "changed D069 Base/View row total")?;

    let expected = grid_points()?;
    let mut cell_groups: BTreeMap<(u64, bool, bool), BTreeSet<GridPoint>> = BTreeMap::new();
    let mut selected_cells = 0usize;
    for value in raw_cells {
        if value["arm"] == "base" && value["path"] == "view" {
            let g = num(value, "g", "missing D069 cell link")?;
            let pending = boolean(value, "pending", "missing D069 pending flag")?;
            let late = boolean(value, "late", "missing D069 loss flag")?;
            check(matches!(g, 50 | 100), "unknown D069 cell link")?;
            let point = GridPoint {
                check_ns: num(value, "check_ns", "missing D069 check price")?,
                write_ns: num(value, "write_ns", "missing D069 write price")?,
                bytes_ns: num(value, "bytes_ns", "missing D069 byte price")?,
                flight_ns: num(value, "flight_ns", "missing D069 flight price")?,
            };
            check(
                expected.contains(&point),
                "D069 cell point outside frozen grid",
            )?;
            check(
                cell_groups
                    .entry((g, pending, late))
                    .or_default()
                    .insert(point),
                "duplicate D069 grid point",
            )?;
            selected_cells += 1;
        }
    }
    check(
        selected_cells == 1152 && cell_groups.len() == 8,
        "changed D069 Base/View grid cardinality",
    )?;
    let mut cases = BTreeMap::new();
    for g in [50u64, 100] {
        for pending in [false, true] {
            let early = row_groups
                .get(&(g, pending, false))
                .ok_or_else(|| invalid("missing D069 early rows"))?;
            let late = row_groups
                .get(&(g, pending, true))
                .ok_or_else(|| invalid("missing D069 late rows"))?;
            let early_points = cell_groups
                .get(&(g, pending, false))
                .ok_or_else(|| invalid("missing D069 early grid"))?;
            let late_points = cell_groups
                .get(&(g, pending, true))
                .ok_or_else(|| invalid("missing D069 late grid"))?;
            check(
                *early_points == expected && *late_points == expected,
                "incomplete D069 Base/View grid",
            )?;
            cases.insert(
                (g, pending),
                CaseData {
                    early: early.clone(),
                    late: late.clone(),
                    points: early_points.iter().copied().collect(),
                },
            );
        }
    }
    check(cases.len() == 4, "changed D069 Base/View cases")?;
    Ok(LayoutData { cases })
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

fn first_fit(value: &Value) -> Result<()> {
    check(
        value["pct"].as_u64() == Some(297) && value["fits"].as_bool() == Some(true),
        "missing D070 297% first fit",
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
    Ok(())
}

fn witness(value: &Value) -> Result<()> {
    check(
        value["kind"] == "preceding_failure"
            && value["pct"].as_u64() == Some(296)
            && value["fits"].as_bool() == Some(false),
        "changed D070 296% failure",
    )?;
    let observations = value["observations"]
        .as_array()
        .ok_or_else(|| invalid("missing D070 failure calendar"))?;
    check(observations.len() == 7, "lost D070 failure calendar row")?;
    let mut failed = Vec::new();
    let mut first = None;
    for (index, item) in observations.iter().enumerate() {
        let passed = observation(item, D070_CALENDARS[index])?;
        if !passed {
            if first.is_none() {
                first = Some((
                    index,
                    item["scenario"].as_str().unwrap_or("").to_string(),
                    item["mask"].as_u64().unwrap_or_default(),
                    item["reason"].as_str().unwrap_or("").to_string(),
                ));
            }
            failed.push(D070_CALENDARS[index]);
        }
    }
    check(!failed.is_empty(), "D070 failure witness passed")?;
    check(
        value["failed_scenarios"] == json!(failed),
        "changed D070 failure scenario list",
    )?;
    let (index, scenario, mask, reason) = first.ok_or_else(|| invalid("missing D070 failure"))?;
    check(
        value["scenario_index"].as_u64() == Some(index as u64)
            && value["scenario"].as_str() == Some(scenario.as_str())
            && value["mask"].as_u64() == Some(mask)
            && value["reason"].as_str() == Some(reason.as_str()),
        "changed D070 failure witness",
    )?;
    Ok(())
}

fn parse_link(value: &Value, g: u64, route: &str, service: u64) -> Result<ColdLink> {
    check(
        value["g"].as_u64() == Some(g)
            && value["route"].as_str() == Some(route)
            && value["service"].as_u64() == Some(service)
            && value["fits"].as_bool() == Some(true),
        "changed D070 cold route or fit",
    )?;
    let points = value["points"]
        .as_array()
        .ok_or_else(|| invalid("missing D070 cold points"))?;
    check(points.len() == 3, "changed D070 cold point count")?;
    let expected = [(2u64, 11u64), (3, 8), (6, 4)];
    let mut allocations = Vec::new();
    for (index, (owners, lanes)) in expected.into_iter().enumerate() {
        let point = &points[index];
        check(
            point["owners"].as_u64() == Some(owners)
                && point["lanes"].as_u64() == Some(lanes)
                && point["fits"].as_bool() == Some(true)
                && point["first_pct"].as_u64() == Some(297),
            "changed D070 cold allocation or first fit",
        )?;
        first_fit(&point["first_fit"])?;
        witness(&point["witness"])?;
        allocations.push([owners, lanes]);
    }
    Ok(ColdLink {
        g,
        route: route.into(),
        service,
        fits: true,
        allocations,
        first_pct: 297,
        failure_pct: 296,
    })
}

pub(super) fn parse_cold(lifecycle: &Value) -> Result<Cold> {
    check(
        lifecycle["schema"] == "qoredb-goals/lifecycle-space/v1",
        "wrong D070 lifecycle schema",
    )?;
    let calendars = lifecycle["cold"]
        .as_array()
        .ok_or_else(|| invalid("missing D070 cold calendars"))?;
    check(
        calendars.len() == 2
            && calendars[0]["projection"].as_u64() == Some(196_608)
            && calendars[0]["projection_kind"] == "full",
        "changed D070 full control calendar",
    )?;
    let value = &calendars[1];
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
            && value["order"].as_u64() == Some(D070_ORDER)
            && value["search"].as_u64() == Some(D070_SEARCH)
            && value["fits"].as_bool() == Some(true),
        "changed D070 frontier calendar or rates",
    )?;
    let no_retirement = value["no_retirement"].clone();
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
    )?;
    let links = value["links"]
        .as_array()
        .ok_or_else(|| invalid("missing D070 cold links"))?;
    check(links.len() == 2, "changed D070 cold link count")?;
    let first = parse_link(&links[0], 50, "one-cycle", 6)?;
    let second = parse_link(&links[1], 100, "two-fixed", 7)?;
    let mut link_fits = BTreeMap::new();
    link_fits.insert(first.g, first.fits);
    link_fits.insert(second.g, second.fits);
    Ok(Cold {
        projection: D070_PROJECTION,
        per: D070_PER,
        hot: D070_HOT,
        stock: D070_STOCK,
        space: D070_SPACE,
        audit: D070_AUDIT,
        repair: D070_REPAIR,
        order: D070_ORDER,
        search: D070_SEARCH,
        links: vec![first, second],
        link_fits,
        no_retirement,
    })
}
