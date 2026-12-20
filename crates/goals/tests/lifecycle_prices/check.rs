use super::model::{Expected, LOCAL, VOTE, arr, b, opt_u64, s, u};
use serde_json::Value;

const MASK_STOCK: u64 = 32;
const SCENARIOS: [&str; 7] = [
    "branch-drift",
    "clock-only",
    "dispersed",
    "grouped",
    "growth",
    "link-loss",
    "local-floor",
];

struct V {
    n: usize,
}

macro_rules! ck {
    ($v:expr, $cond:expr, $($msg:tt)*) => {{
        $v.n += 1;
        if !($cond) { return Err(format!($($msg)*)); }
    }};
}

pub fn validate(report: &Value, exp: &Expected, max_pct: u64) -> Result<usize, String> {
    let mut v = V { n: 0 };
    ck!(
        v,
        s(report, "schema")? == "qoredb-goals/lifecycle-space/v1",
        "schema"
    );
    ck!(v, s(report, "plan_sha256")? == exp.plan_sha, "plan_sha256");
    ck!(
        v,
        s(report, "layout_space_sha256")? == exp.layout_space_sha,
        "layout_space_sha256"
    );
    ck!(
        v,
        s(report, "layout_receipt_sha256")? == exp.layout_receipt_sha,
        "layout_receipt_sha256"
    );
    for k in [
        "qualification_evidence",
        "representative",
        "hardware_verified",
        "deployment_authorized",
    ] {
        ck!(v, !b(report, k)?, "evidence flag {k}");
    }
    let cal = report.get("calibration").ok_or("missing calibration")?;
    ck!(
        v,
        u(cal, "histories")? == exp.calibration.histories,
        "calibration histories"
    );
    ck!(
        v,
        u(cal, "useful")? == exp.calibration.useful,
        "calibration useful"
    );
    ck!(
        v,
        u(cal, "ledger")? == exp.calibration.ledger,
        "calibration ledger"
    );
    ck!(
        v,
        u(cal, "projection")? == exp.calibration.projection,
        "calibration projection"
    );
    ck!(
        v,
        u(cal, "max_vote_plus_all_seals")? == exp.calibration.max_vote_plus_all_seals,
        "calibration peak"
    );
    ck!(
        v,
        !b(cal, "observed_window_projection")?,
        "calibration observed_window_projection"
    );
    let report_cold = arr(report, "cold")?;
    ck!(v, report_cold.len() == exp.cold.len(), "cold count");
    for (i, expected) in exp.cold.iter().enumerate() {
        validate_calendar(&mut v, &report_cold[i], expected, max_pct, i)?;
    }
    let cells = arr(report, "cells")?;
    ck!(v, cells.len() == exp.cells.len(), "cell count");
    for (i, expected) in exp.cells.iter().enumerate() {
        validate_cell(&mut v, &cells[i], expected, i)?;
    }
    let summary = report.get("summary").ok_or("missing summary")?;
    ck!(
        v,
        u(summary, "cells")? == exp.cells.len() as u64,
        "summary cells"
    );
    ck!(
        v,
        summary.get("vote_ns") == Some(&serde_json::json!(VOTE)),
        "summary vote_ns"
    );
    ck!(
        v,
        summary.get("local_ns") == Some(&serde_json::json!(LOCAL)),
        "summary local_ns"
    );
    ck!(
        v,
        b(summary, "scalar_admitted")? == exp.summary.scalar_admitted,
        "summary scalar_admitted"
    );
    ck!(
        v,
        u(summary, "combined_positions")? == 8,
        "summary combined_positions"
    );
    ck!(
        v,
        !b(summary, "second_full_over_pending")?,
        "summary second_full_over_pending"
    );
    let groups = arr(summary, "groups")?;
    ck!(
        v,
        groups.len() == exp.summary.groups.len(),
        "summary group count"
    );
    for (i, expected) in exp.summary.groups.iter().enumerate() {
        let g = &groups[i];
        ck!(
            v,
            u(g, "projection")? == expected.projection,
            "group projection"
        );
        ck!(v, u(g, "g")? == expected.g, "group g");
        ck!(v, b(g, "pending")? == expected.pending, "group pending");
        ck!(v, u(g, "paired")? == expected.paired, "group paired");
        let best = arr(g, "best_clock_ns")?;
        ck!(v, best.len() == 3, "best_clock_ns length");
        for k in 0..3 {
            let got = match &best[k] {
                Value::Null => None,
                x => Some(x.as_u64().ok_or("best_clock_ns")?),
            };
            ck!(v, got == expected.best_clock_ns[k], "best_clock_ns[{k}]");
        }
        let joint = arr(g, "joint")?;
        ck!(v, joint.len() == 3, "joint length");
        for k in 0..3 {
            let row = joint[k].as_array().ok_or("joint row")?;
            ck!(v, row.len() == 4, "joint row length");
            for j in 0..4 {
                ck!(
                    v,
                    row[j].as_u64() == Some(expected.joint[k][j]),
                    "joint[{k}][{j}]"
                );
            }
        }
        let eq = arr(g, "equal_price_counts")?;
        ck!(v, eq.len() == 3, "equal_price_counts length");
        for k in 0..3 {
            ck!(
                v,
                eq[k].as_u64() == Some(expected.equal_price_counts[k]),
                "equal_price_counts[{k}]"
            );
        }
    }
    Ok(v.n)
}

fn validate_cell(
    v: &mut V,
    cell: &Value,
    exp: &super::model::Cell,
    idx: usize,
) -> Result<(), String> {
    let p = cell.get("price").ok_or("missing price")?;
    ck!(v, u(p, "g")? == exp.price.g, "cell {idx} price.g");
    ck!(v, b(p, "late")? == exp.price.late, "cell {idx} price.late");
    ck!(
        v,
        b(p, "pending")? == exp.price.pending,
        "cell {idx} price.pending"
    );
    ck!(
        v,
        u(p, "check_ns")? == exp.price.check_ns,
        "cell {idx} price.check_ns"
    );
    ck!(
        v,
        u(p, "write_ns")? == exp.price.write_ns,
        "cell {idx} price.write_ns"
    );
    ck!(
        v,
        u(p, "flight_ns")? == exp.price.flight_ns,
        "cell {idx} price.flight_ns"
    );
    ck!(
        v,
        u(p, "bytes_ns")? == exp.price.bytes_ns,
        "cell {idx} price.bytes_ns"
    );
    ck!(
        v,
        u(cell, "projection")? == exp.projection,
        "cell {idx} projection"
    );
    ck!(
        v,
        b(cell, "cold_fit")? == exp.cold_fit,
        "cell {idx} cold_fit"
    );
    ck!(
        v,
        u(cell, "extra_ns")? == exp.extra_ns,
        "cell {idx} extra_ns"
    );
    ck!(
        v,
        u(cell, "support_cpu_ns_s")? == exp.support_cpu_ns_s,
        "cell {idx} support_cpu_ns_s"
    );
    let limits = arr(cell, "limits")?;
    ck!(
        v,
        limits.len() == exp.limits.len(),
        "cell {idx} limits count"
    );
    for (k, expected) in exp.limits.iter().enumerate() {
        let l = &limits[k];
        ck!(
            v,
            u(l, "vote_ns")? == expected.vote_ns,
            "cell {idx} limit {k} vote"
        );
        ck!(
            v,
            opt_u64(l, "max_local_ns")? == expected.max_local_ns,
            "cell {idx} limit {k} max_local_ns"
        );
        ck!(
            v,
            u(l, "next_ns")? == expected.next_ns,
            "cell {idx} limit {k} next_ns"
        );
        ck!(
            v,
            s(l, "binding")? == expected.binding,
            "cell {idx} limit {k} binding"
        );
        ck!(
            v,
            b(l, "cpu_binding")? == expected.cpu_binding,
            "cell {idx} limit {k} cpu_binding"
        );
        let fits = arr(l, "fits")?;
        ck!(v, fits.len() == 4, "cell {idx} limit {k} fits length");
        for j in 0..4 {
            ck!(
                v,
                fits[j].as_bool() == Some(expected.fits[j]),
                "cell {idx} limit {k} fits[{j}]"
            );
        }
        ck!(
            v,
            b(l, "equal_fit")? == expected.equal_fit,
            "cell {idx} limit {k} equal_fit"
        );
    }
    Ok(())
}

struct PointVerdict {
    first_cap: Option<u64>,
    first: Vec<(String, bool)>,
    witness_cap: Option<u64>,
    witness: Vec<(String, bool)>,
}

fn validate_calendar(
    v: &mut V,
    cal: &Value,
    exp: &super::model::Calendar,
    max_pct: u64,
    idx: usize,
) -> Result<(), String> {
    ck!(
        v,
        s(cal, "schema")? == "qoredb-goals/upstream-lifecycle/v1",
        "cold {idx} schema"
    );
    ck!(
        v,
        s(cal, "plan_sha256")? == exp.upstream_plan_sha,
        "cold {idx} plan_sha256"
    );
    ck!(
        v,
        s(cal, "prices_sha256")? == exp.prices_sha,
        "cold {idx} prices_sha256"
    );
    ck!(
        v,
        u(cal, "projection")? == exp.projection,
        "cold {idx} projection"
    );
    ck!(v, s(cal, "projection_kind")? == exp.kind, "cold {idx} kind");
    ck!(v, u(cal, "per")? == exp.rates.per, "cold {idx} per");
    ck!(v, u(cal, "hot")? == exp.rates.hot, "cold {idx} hot");
    ck!(v, u(cal, "stock")? == exp.rates.stock, "cold {idx} stock");
    ck!(v, u(cal, "space")? == exp.rates.space, "cold {idx} space");
    ck!(v, u(cal, "audit")? == exp.rates.audit, "cold {idx} audit");
    ck!(
        v,
        u(cal, "repair")? == exp.rates.repair,
        "cold {idx} repair"
    );
    ck!(v, u(cal, "order")? == exp.rates.order, "cold {idx} order");
    ck!(
        v,
        u(cal, "search")? == exp.rates.search,
        "cold {idx} search"
    );
    let nr = cal.get("no_retirement").ok_or("missing no_retirement")?;
    for k in [
        "bytes_per_decision",
        "useful_bytes",
        "ratio_floor",
        "ratio_ceil",
        "ratio_ppm",
        "limit_multiple",
        "limit_bytes_per_decision",
        "within_16x_limit",
    ] {
        ck!(
            v,
            nr.get(k) == exp.no_retirement.get(k),
            "cold {idx} no_retirement {k}"
        );
    }
    for k in [
        "qualification_evidence",
        "representative",
        "hardware_verified",
        "deployment_authorized",
    ] {
        ck!(v, !b(cal, k)?, "cold {idx} flag {k}");
    }
    let links = arr(cal, "links")?;
    ck!(v, links.len() == 2, "cold {idx} links count");
    let mut all = Vec::new();
    let mut link_any = false;
    for (li, &(g_expected, route, service)) in [(50u64, "one-cycle", 6u64), (100, "two-fixed", 7)]
        .iter()
        .enumerate()
    {
        let link = &links[li];
        ck!(v, u(link, "g")? == g_expected, "cold {idx} link g");
        ck!(v, s(link, "route")? == route, "cold {idx} link route");
        ck!(v, u(link, "service")? == service, "cold {idx} link service");
        let points = arr(link, "points")?;
        ck!(v, points.len() == 3, "cold {idx} points count");
        let mut any = false;
        let mut verdicts = Vec::new();
        for (pi, &(owners, lanes)) in [(2u64, 11u64), (3, 8), (6, 4)].iter().enumerate() {
            let point = &points[pi];
            ck!(v, u(point, "owners")? == owners, "cold {idx} point owners");
            ck!(v, u(point, "lanes")? == lanes, "cold {idx} point lanes");
            let first_pct = opt_u64(point, "first_pct")?;
            let first_fit = point.get("first_fit").ok_or("missing first_fit")?;
            let witness = point.get("witness").ok_or("missing witness")?;
            any |= first_pct.is_some();
            ck!(
                v,
                b(point, "fits")? == first_pct.is_some(),
                "cold {idx} point fits flag"
            );
            if let Some(pct) = first_pct {
                ck!(
                    v,
                    (100..=max_pct).contains(&pct),
                    "cold {idx} first_pct range"
                );
                ck!(v, !first_fit.is_null(), "cold {idx} missing first_fit");
                ck!(v, u(first_fit, "pct")? == pct, "cold {idx} first_fit pct");
                ck!(v, b(first_fit, "fits")?, "cold {idx} first_fit fits");
                let obs = arr(first_fit, "observations")?;
                ck!(
                    v,
                    obs.len() == SCENARIOS.len(),
                    "cold {idx} first_fit observations"
                );
                let mut first = Vec::new();
                for (oi, o) in obs.iter().enumerate() {
                    let info = validate_obs(v, o, &format!("cold {idx} first_fit {oi}"))?;
                    ck!(
                        v,
                        info.0 == SCENARIOS[oi],
                        "cold {idx} first_fit scenario order"
                    );
                    ck!(v, info.1, "cold {idx} first_fit scenario not passing");
                    first.push(info);
                }
                let (witness_cap, witness_verdicts) = if pct > 100 {
                    ck!(
                        v,
                        !witness.is_null(),
                        "cold {idx} missing preceding witness"
                    );
                    let (wv, wp) = validate_witness(v, witness, "preceding_failure", pct - 1, idx)?;
                    ck!(v, wp == pct - 1, "cold {idx} preceding witness pct");
                    (Some(pct - 1), wv)
                } else {
                    ck!(v, witness.is_null(), "cold {idx} unexpected witness at 100");
                    (None, Vec::new())
                };
                verdicts.push(PointVerdict {
                    first_cap: Some(pct),
                    first,
                    witness_cap,
                    witness: witness_verdicts,
                });
            } else {
                ck!(v, first_fit.is_null(), "cold {idx} unexpected first_fit");
                ck!(v, !witness.is_null(), "cold {idx} missing max-cap witness");
                let (wv, wp) = validate_witness(v, witness, "max_cap_failure", max_pct, idx)?;
                ck!(v, wp == max_pct, "cold {idx} max-cap witness pct");
                verdicts.push(PointVerdict {
                    first_cap: None,
                    first: Vec::new(),
                    witness_cap: Some(max_pct),
                    witness: wv,
                });
            }
        }
        ck!(v, b(link, "fits")? == any, "cold {idx} link fits");
        link_any |= any;
        all.push(verdicts);
    }
    ck!(v, b(cal, "fits")? == link_any, "cold {idx} calendar fits");
    for pi in 0..3 {
        let (a, b) = (&all[0][pi], &all[1][pi]);
        if let (Some(ca), Some(cb)) = (a.first_cap, b.first_cap)
            && ca == cb
        {
            ck!(
                v,
                a.first == b.first,
                "cold {idx} point {pi} first verdicts across links"
            );
        }
        if let (Some(ca), Some(cb)) = (a.witness_cap, b.witness_cap)
            && ca == cb
        {
            ck!(
                v,
                a.witness == b.witness,
                "cold {idx} point {pi} witness verdicts across links"
            );
        }
        if !a.first.is_empty() && !b.first.is_empty() {
            let names_a = a.first.iter().map(|x| &x.0).collect::<Vec<_>>();
            let names_b = b.first.iter().map(|x| &x.0).collect::<Vec<_>>();
            ck!(
                v,
                names_a == names_b,
                "cold {idx} point {pi} first scenario names across links"
            );
        }
        if !a.witness.is_empty() && !b.witness.is_empty() {
            let names_a = a.witness.iter().map(|x| &x.0).collect::<Vec<_>>();
            let names_b = b.witness.iter().map(|x| &x.0).collect::<Vec<_>>();
            ck!(
                v,
                names_a == names_b,
                "cold {idx} point {pi} witness scenario names across links"
            );
        }
    }
    Ok(())
}

#[path = "witness.rs"]
mod witness;
use witness::{validate_obs, validate_witness};
