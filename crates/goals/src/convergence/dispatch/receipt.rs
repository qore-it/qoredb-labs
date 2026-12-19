use super::super::{Result, check, invalid};
use super::clock::{GROUP_SAVED_ROUNDS, ROUND_NS, Row};
use super::{FINITE_PLAN, FINITE_PROTOCOL, UPSTREAM_PLAN, UPSTREAM_PROTOCOL};
use crate::canonical::sha256_hex;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

mod routes;
pub(super) use routes::{controls, scenario_controls, upstream_clock};

fn value_at<'a>(value: &'a Value, key: &str, message: &str) -> Result<&'a Value> {
    value.get(key).ok_or_else(|| invalid(message))
}

fn array_at<'a>(value: &'a Value, key: &str, message: &str) -> Result<&'a Vec<Value>> {
    value
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| invalid(message))
}

fn u64_at(value: &Value, key: &str, message: &str) -> Result<u64> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| invalid(message))
}

fn to_u64(value: u128, message: &str) -> Result<u64> {
    u64::try_from(value).map_err(|_| invalid(message))
}

fn find_scan(pv: &Value) -> Result<&Value> {
    let clocks = array_at(pv, "clocks", "missing D063 clocks")?;
    let mut found = None;
    for clock in clocks {
        if clock["serving"] == "scan" {
            check(found.is_none(), "multiple scan clocks")?;
            found = Some(clock);
        }
    }
    found.ok_or_else(|| invalid("missing scan clock"))
}

pub(super) fn scan_link(pv: &Value, gbps: u64) -> Result<&Value> {
    let links = array_at(find_scan(pv)?, "links", "missing scan links")?;
    let mut found = None;
    for link in links {
        if link["gbps"] == json!(gbps) {
            check(found.is_none(), "duplicate scan link")?;
            found = Some(link);
        }
    }
    found.ok_or_else(|| invalid("missing requested scan link"))
}

fn expected_labels(pv: &Value) -> Result<Vec<String>> {
    let source = value_at(pv, "source", "missing finite capture")?;
    let windows = array_at(source, "windows", "missing capture windows")?;
    check(windows.len() == 10, "changed capture row count")?;
    let mut labels = Vec::new();
    for window in windows {
        let shape = window["shape"]
            .as_str()
            .ok_or_else(|| invalid("missing capture shape"))?;
        let ordinal = u64_at(window, "ordinal", "missing capture ordinal")?;
        let steps = array_at(window, "steps", "missing capture steps")?;
        check(!steps.is_empty(), "empty capture steps")?;
        labels.push(format!("{shape}:{ordinal}"));
    }
    let calibrations = array_at(pv, "calibrations", "missing calibrations")?;
    check(calibrations.len() == 2, "changed calibration count")?;
    let scenarios = array_at(pv, "scenarios", "missing scenarios")?;
    let mut smalls = BTreeSet::new();
    for scenario in scenarios {
        smalls.insert(u64_at(scenario, "small", "missing small workload")?);
    }
    check(!smalls.is_empty(), "missing sustained workloads")?;
    for calibration in 0..calibrations.len() {
        for small in &smalls {
            labels.push(format!("steady:{calibration}:{small}"));
        }
    }
    Ok(labels)
}

fn linked_bound(d64: &Value, d63: &Value) -> Result<()> {
    check(
        d64["budget_ns"] == d63["budget_ns"]
            && d64["max_ns"] == d63["ceiling_ns"]
            && d64["binding"] == d63["binding"]
            && d64["next_ns"] == d63["next_ns"]
            && d64["next_used_ns"] == d63["next_used_ns"]
            && d64["probe"] == d63["probe_fits"]
            && d64["two_force_ns"] == d63["second_force_ceiling_ns"],
        "changed linked clock boundary",
    )
}

pub(super) fn validate(
    fp: &Value,
    up: &Value,
    pv: &Value,
    uv: &Value,
    prices: &[u8],
) -> Result<()> {
    check(
        pv["schema"] == json!(super::super::finite::SCHEMA)
            && uv["schema"] == json!("qoredb-goals/upstream-study/v1"),
        "changed linked receipt schema",
    )?;
    check(
        fp["schema"] == json!("qoredb-goals/finite-plan/v1")
            && up["schema"] == json!("qoredb-goals/upstream-plan/v1"),
        "changed embedded plan schema",
    )?;
    check(
        &pv["plan"] == fp && &uv["plan"] == up,
        "receipt plan differs from embedded plan",
    )?;
    check(
        pv["plan_sha256"] == json!(sha256_hex(FINITE_PLAN))
            && uv["plan_sha256"] == json!(sha256_hex(UPSTREAM_PLAN)),
        "changed plan digest",
    )?;
    check(
        fp["protocol_sha256"] == json!(sha256_hex(FINITE_PROTOCOL))
            && up["protocol_sha256"] == json!(sha256_hex(UPSTREAM_PROTOCOL)),
        "changed embedded protocol digest",
    )?;
    check(
        up["prices_sha256"] == json!(sha256_hex(prices)),
        "D064 prices link mismatch",
    )?;
    check(
        fp["qualification_evidence"] == false && up["qualification_evidence"] == false,
        "plan claims evidence",
    )?;
    for flag in [
        "qualification_evidence",
        "hardware_verified",
        "representative",
        "deployment_authorized",
    ] {
        check(
            pv[flag] == false && uv[flag] == false,
            "receipt claims evidence or authority",
        )?;
    }
    for key in [
        "links_gbps",
        "lanes",
        "max_owners_per_2pb",
        "max_capacity_pct",
        "probe_device_ns",
    ] {
        check(fp.get(key) == up.get(key), "linked menu mismatch")?;
    }
    check(
        uv["control"] == pv["summary"]
            && uv["terms"] == pv["calibrations"]
            && uv["scenarios"] == pv["scenarios"],
        "changed D063 control link",
    )?;

    let menu_values = array_at(fp, "links_gbps", "missing link menu")?;
    check(!menu_values.is_empty(), "empty link menu")?;
    let mut menu = Vec::new();
    for item in menu_values {
        menu.push(
            item.as_u64()
                .ok_or_else(|| invalid("invalid link menu item"))?,
        );
    }
    check(
        menu.contains(&50) && menu.contains(&100),
        "missing scan rate",
    )?;

    let scan = find_scan(pv)?;
    check(scan["terms"] == "none", "changed scan term calibration")?;
    let scan_links = array_at(scan, "links", "missing scan links")?;
    check(scan_links.len() == menu.len(), "changed scan link menu")?;
    let labels = expected_labels(pv)?;
    for (link, &gbps) in scan_links.iter().zip(&menu) {
        check(link["gbps"] == json!(gbps), "changed scan link rate")?;
        let charges = array_at(link, "charges", "missing scan charges")?;
        check(charges.len() == labels.len(), "changed scan row count")?;
        for (charge, label) in charges.iter().zip(&labels) {
            check(charge["label"] == json!(label), "changed scan row order")?;
        }
    }
    check(
        uv["ordering_bps"] == scan["ingress_bps"],
        "changed ordering ingress rate",
    )?;

    let services = array_at(uv, "services", "missing upstream services")?;
    check(
        services.len() == menu.len() + 3,
        "changed service menu size",
    )?;
    let helper = u64_at(up, "helper_gbps", "missing helper rate")?;
    let fabric = u64_at(up, "fabric_gbps", "missing fabric rate")?;
    let narrow = u64_at(up, "narrow_gbps", "missing narrow rate")?;
    let compute = u64_at(up, "compute_bps", "missing compute rate")?;
    let stress = u64_at(up, "stress_bps", "missing stress rate")?;
    check(
        services[0]["case"] == "separate"
            && services[0]["shared_gbps"].is_null()
            && services[0]["fabric_gbps"] == json!(fabric)
            && services[0]["cpu_bps"] == json!(compute),
        "changed separate service control",
    )?;
    for (index, &gbps) in menu.iter().enumerate() {
        let service = &services[index + 1];
        check(
            service["case"] == "shared"
                && service["shared_gbps"] == json!(gbps)
                && service["fabric_gbps"] == json!(fabric)
                && service["cpu_bps"] == json!(compute),
            "changed shared service menu",
        )?;
    }
    let common = &services[menu.len() + 1];
    check(
        common["case"] == "common-cut"
            && common["shared_gbps"] == json!(helper)
            && common["fabric_gbps"] == json!(narrow)
            && common["cpu_bps"] == json!(compute),
        "changed common cut control",
    )?;
    let stressed = &services[menu.len() + 2];
    check(
        stressed["case"] == "compute"
            && stressed["shared_gbps"] == json!(helper)
            && stressed["fabric_gbps"] == json!(fabric)
            && stressed["cpu_bps"] == json!(stress),
        "changed compute control",
    )?;

    let clocks = array_at(uv, "clocks", "missing upstream clocks")?;
    check(clocks.len() == menu.len(), "changed upstream clock menu")?;
    for ((clock, link), &gbps) in clocks.iter().zip(scan_links).zip(&menu) {
        check(clock["gbps"] == json!(gbps), "changed upstream clock rate")?;
        linked_bound(&clock["recorded"], &link["recorded"])?;
        linked_bound(&clock["submitted"], &link["coalesced"])?;
    }
    let summaries = array_at(&uv["summary"], "prices", "missing summary prices")?;
    for entry in summaries {
        let gbps = u64_at(entry, "gbps", "missing summary rate")?;
        let clock = clocks
            .iter()
            .find(|clock| clock["gbps"] == json!(gbps))
            .ok_or_else(|| invalid("summary rate outside clocks"))?;
        let service = u64_at(entry, "service", "missing summary service")?;
        check(
            (service as usize) < services.len(),
            "summary service outside menu",
        )?;
        let fits = array_at(entry, "cold_fits", "missing cold fits")?;
        if fits.is_empty() {
            check(
                entry["recorded_device_ns"].is_null() && entry["submitted_device_ns"].is_null(),
                "empty cold fit has device price",
            )?;
        } else {
            check(
                entry["recorded_device_ns"] == clock["recorded"]["max_ns"]
                    && entry["submitted_device_ns"] == clock["submitted"]["max_ns"],
                "summary clock differs from upstream clock",
            )?;
        }
    }
    Ok(())
}

pub(super) fn rows(pv: &Value, gbps: u64) -> Result<Vec<Row>> {
    let source = value_at(pv, "source", "missing finite capture")?;
    let windows = array_at(source, "windows", "missing capture windows")?;
    let mut by_label = BTreeMap::new();
    for window in windows {
        let shape = window["shape"]
            .as_str()
            .ok_or_else(|| invalid("missing capture shape"))?;
        let ordinal = u64_at(window, "ordinal", "missing capture ordinal")?;
        let label = format!("{shape}:{ordinal}");
        check(by_label.insert(label, window).is_none(), "duplicate window")?;
    }
    let labels = expected_labels(pv)?;
    let link = scan_link(pv, gbps)?;
    let charges = array_at(link, "charges", "missing scan charges")?;
    check(
        charges.len() == 14 && charges.len() == labels.len(),
        "wrong scan charge count",
    )?;
    let client_turn = u64_at(&pv["plan"], "client_turn_ns", "missing client turn")?;
    let mut rows = Vec::new();
    let mut seen = BTreeSet::new();
    for (index, charge) in charges.iter().enumerate() {
        let label = charge["label"]
            .as_str()
            .ok_or_else(|| invalid("missing scan label"))?
            .to_string();
        check(label == labels[index], "changed scan row order")?;
        check(seen.insert(label.clone()), "duplicate scan row")?;
        let budget_ns = u64_at(charge, "budget_ns", "missing scan budget")?;
        let count = u64_at(charge, "count", "missing scan count")?;
        check(count > 0, "zero scan count")?;
        let wire_bytes = u64_at(charge, "wire_bytes", "missing wire bytes")?;
        let wire_ns = u64_at(charge, "wire_ns", "missing wire time")?;
        let fixed_ns = u64_at(charge, "fixed_ns", "missing fixed time")?;
        let caller_ns = u64_at(charge, "caller_ns", "missing caller time")?;
        let saved_ns = u64_at(charge, "saved_ns", "missing saved time")?;

        let (steady, dependent, rounds, grouped_rounds) =
            if let Some(&window) = by_label.get(&label) {
                check(count == 1, "capture count changed")?;
                let shape = window["shape"]
                    .as_str()
                    .ok_or_else(|| invalid("missing capture shape"))?;
                let ordinal = u64_at(window, "ordinal", "missing capture ordinal")?;
                let steps = array_at(window, "steps", "missing capture steps")?;
                let dependent = shape == "Reply" && ordinal > 0;
                if dependent {
                    check(
                        steps.len() == 14
                            && steps[0]["kind"] == "View"
                            && steps[1]["kind"] == "Observe"
                            && steps[2..9]
                                .iter()
                                .all(|step| step["kind"] == "View" && step == &steps[2])
                            && steps[9]["kind"] == "Offer",
                        "invalid adjacent dependent views",
                    )?;
                    check(
                        saved_ns == ROUND_NS * GROUP_SAVED_ROUNDS && caller_ns == client_turn,
                        "unearned dependent overlap or caller turn",
                    )?;
                } else {
                    check(
                        saved_ns == 0 && caller_ns == 0,
                        "unearned capture overlap or caller turn",
                    )?;
                }
                let rounds = u64::try_from(steps.len()).map_err(|_| invalid("too many steps"))?;
                let grouped_rounds = if dependent {
                    rounds
                        .checked_sub(GROUP_SAVED_ROUNDS)
                        .ok_or_else(|| invalid("dependent window lacks six rounds"))?
                } else {
                    rounds
                };
                (false, dependent, rounds, grouped_rounds)
            } else if label.starts_with("steady:") {
                check(
                    saved_ns == 0 && caller_ns == 0,
                    "unearned sustained overlap or caller turn",
                )?;
                (true, false, 2, 2)
            } else {
                return Err(invalid("unknown scan row"));
            };

        let total_rounds = u128::from(rounds) * u128::from(count);
        let deducted =
            u128::from(wire_ns) + u128::from(caller_ns) + u128::from(ROUND_NS) * total_rounds;
        let fixed = u128::from(fixed_ns);
        check(fixed >= deducted, "unfunded scan fixed base")?;
        let base_ns = to_u64(fixed - deducted, "scan local base overflow")?;
        rows.push(Row {
            label,
            budget_ns,
            count,
            wire_bytes,
            wire_ns,
            caller_ns,
            saved_ns,
            base_ns,
            rounds,
            grouped_rounds,
            dependent,
            steady,
        });
    }
    check(rows.len() == 14, "wrong scan rows")?;
    Ok(rows)
}
