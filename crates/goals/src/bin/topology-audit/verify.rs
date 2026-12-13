//! Frozen-anchor and ledger checks for the independent topology audit.

use super::model::{self, Calendar, LAYOUTS, LOADS, MAX_BODY, Service, ceiling};
use super::{CALENDARS, FROZEN_PLAN, PROTOCOL, Result, SPEC, check_bill, check_row};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::error::Error;

pub(crate) fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(crate) fn issue<T>(message: impl Into<String>) -> Result<T> {
    Err(Box::<dyn Error>::from(message.into()))
}

pub(crate) fn parse_object(bytes: &[u8], context: &str) -> Result<Value> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("{context}: invalid JSON: {error}"))?;
    if !value.is_object() {
        return issue(format!("{context}: expected a JSON object"));
    }
    Ok(value)
}

pub(crate) fn field<'a>(value: &'a Value, key: &str, context: &str) -> Result<&'a Value> {
    value
        .get(key)
        .ok_or_else(|| format!("{context}: missing {key}").into())
}

pub(crate) fn u64_of(value: &Value, context: &str) -> Result<u64> {
    value
        .as_u64()
        .ok_or_else(|| format!("{context}: expected an unsigned integer, got {value}").into())
}

pub(crate) fn expect_u64(value: &Value, key: &str, want: u64, context: &str) -> Result<()> {
    let got = value.get(key).and_then(Value::as_u64);
    if got == Some(want) {
        Ok(())
    } else {
        issue(format!("{context}: {key} is {got:?}, expected {want}"))
    }
}

pub(crate) fn verify_plan(plan: &Value) -> Result<()> {
    if sha(SPEC) != FROZEN_PLAN {
        return issue("plan: frozen digest changed");
    }
    if plan["schema"] != "qoredb-topology/study/v1" {
        return issue("plan: unexpected schema");
    }
    let task = field(plan, "task", "plan")?;
    if task["task"] != "qoredb.multi-pb" || task["failure_family"] != "cold-topology-access" {
        return issue("plan: unexpected task");
    }
    for (key, want) in [
        ("sites", 8),
        ("required", 5),
        ("helpers", 6),
        ("rows", 16),
        ("field", 285),
        ("hot_range_parts", 16),
        ("hot_hits_eighths", 7),
        ("packet_bytes", 4_096),
        ("guard_bytes", 64),
        ("locator_bytes", 16),
        ("pages_per_shape", 1_024),
        ("cohorts", 4),
        ("query_bps", 200_000_000),
        ("probe_ns", 32_000),
        ("reserve_percent", 20),
        ("hot_seconds", 86_400),
        ("audit_seconds", 2_592_000),
        ("repair_seconds", 604_800),
        ("min_restore_bps", 500_000_000),
        ("shared_bps_per_pb", 5_000_000_000),
        ("source_bps_per_pb", 1_600_000_000),
        ("link_bps_per_pb", 1_000_000_000),
        ("ingress_bps_per_pb", 2_250_000_000),
        ("target_bps_per_pb", 2_400_000_000),
    ] {
        expect_u64(plan, key, want, "plan")?;
    }
    let layouts: Vec<&str> = LAYOUTS.iter().map(|layout| layout.name()).collect();
    if plan["layouts"] != json!(layouts) {
        return issue("plan: layout order changed");
    }
    let demands: Vec<&str> = LOADS.iter().map(|load| load.name()).collect();
    if plan["demands"] != json!(demands) {
        return issue("plan: demand order changed");
    }
    if plan["shapes"] != json!(["Opaque", "Logs", "Blend", "Shift"]) {
        return issue("plan: shapes changed");
    }
    if plan["diagonal"] != json!([0, 2, 4, 6, 8, 10, 12, 14]) {
        return issue("plan: diagonal set changed");
    }
    if plan["slow_percent"] != json!([100, 25]) || plan["sizes_pb"] != json!([2, 10]) {
        return issue("plan: slow lane or size grid changed");
    }
    Ok(())
}

pub(crate) fn verify_pages(pages: &Value, plan: &Value) -> Result<[u64; 5]> {
    let context = "pages";
    if pages["schema"] != "qoredb-topology/pages/v1" {
        return issue("pages: unexpected schema");
    }
    if pages["plan_sha256"] != sha(SPEC)
        || pages["plan_frozen_sha256"] != FROZEN_PLAN
        || pages["plan_frozen"] != true
    {
        return issue("pages: plan anchor mismatch");
    }
    if pages["protocol_sha256"] != sha(PROTOCOL) {
        return issue("pages: protocol anchor mismatch");
    }
    if pages["qualification_evidence"] != false {
        return issue("pages: claims qualification evidence");
    }
    let constants = field(pages, "constants", context)?;
    for (key, want) in [
        ("page_bytes", 4_096),
        ("pages_per_shape", 1_024),
        ("cohorts", 4),
        ("packet_bytes", 4_096),
        ("guard_bytes", 64),
        ("locator_bytes", 16),
        ("group_pages", 4),
        ("group_plain_bytes", 16_384),
        ("min_compression_bytes", 1_024),
    ] {
        expect_u64(constants, key, want, context)?;
    }
    let shapes = field(plan, "shapes", "plan")?
        .as_array()
        .ok_or("plan: shapes is not a list")?;
    let rows = field(pages, "rows", context)?
        .as_array()
        .ok_or("pages: rows is not a list")?;
    if shapes.len() != 4 || rows.len() != 16 {
        return issue("pages: wrong shape or row count");
    }
    let mut bodies = [1_000_000u64; 5];
    for index in 0..4 {
        let row = &rows[4 * index + 2];
        let label = format!("pages: packed row {index}");
        if row["shape"] != shapes[index] || row["mode"] != "Packed" {
            return issue(format!("{label}: wrong shape or mode"));
        }
        expect_u64(row, "pages", 1_024, &label)?;
        expect_u64(row, "reads", 1_024, &label)?;
        let packets = u64_of(field(row, "packets", &label)?, &label)?;
        if !(1..=1_024).contains(&packets) {
            return issue(format!("{label}: packet count {packets} out of range"));
        }
        let stored = u64_of(field(row, "stored_bytes", &label)?, &label)?;
        if u128::from(stored) != u128::from(packets) * 4_160 + 16 * 1_024 {
            return issue(format!("{label}: stored bytes disagree with packets"));
        }
        let used = row.get("used_bytes").and_then(Value::as_u64);
        if let Some(units) = row.get("units").and_then(Value::as_u64)
            && units != 1_024
        {
            return issue(format!("{label}: expected 1024 independent units"));
        }
        if let Some(span) = row.get("max_packets_per_lookup").and_then(Value::as_u64)
            && span != 1
        {
            return issue(format!("{label}: one page lookup spans {span} packets"));
        }
        if let Some(guard) = row.get("guard_bytes").and_then(Value::as_u64)
            && guard != packets * 64
        {
            return issue(format!("{label}: guard bytes disagree with packets"));
        }
        if let Some(locator) = row.get("locator_bytes").and_then(Value::as_u64)
            && locator != 16 * 1_024
        {
            return issue(format!("{label}: locator bytes disagree with pages"));
        }
        if let Some(capacity) = row.get("payload_capacity_bytes").and_then(Value::as_u64)
            && capacity != packets * 4_096
        {
            return issue(format!("{label}: payload capacity disagrees with packets"));
        }
        if let (Some(used), Some(waste)) =
            (used, row.get("tail_waste_bytes").and_then(Value::as_u64))
            && used + waste != packets * 4_096
        {
            return issue(format!(
                "{label}: used plus tail waste is not packet charge"
            ));
        }
        if let Some(cohorts) = row.get("cohort_packets").and_then(Value::as_array)
            && (cohorts.len() != 4
                || cohorts.iter().filter_map(Value::as_u64).sum::<u64>() != packets)
        {
            return issue(format!("{label}: cohort packets do not sum to packets"));
        }
        if let Some(lengths) = row.get("lengths").and_then(Value::as_array) {
            let lengths: Vec<u64> = lengths.iter().filter_map(Value::as_u64).collect();
            if lengths.len() != 1_024 || lengths.iter().any(|&len| len > 4_096) {
                return issue(format!("{label}: page lengths are not 1024 bounded pages"));
            }
            if let Some(used) = used
                && lengths.iter().sum::<u64>() != used
            {
                return issue(format!("{label}: page lengths do not sum to used bytes"));
            }
        }
        bodies[index + 1] = (packets * 1_000_000).div_ceil(1_024);
    }
    Ok(bodies)
}

pub(crate) fn verify_mix(mix: &Value) -> Result<Vec<Calendar>> {
    if mix["schema"] != "qoredb-mix/evidence/v1" {
        return issue("mix: unexpected schema");
    }
    if mix["qualification_evidence"] != false {
        return issue("mix: claims qualification evidence");
    }
    if let Some(profile) = mix.get("profile")
        && let Some(sizes) = profile.get("retained_pb")
        && sizes != &json!([2, 10])
    {
        return issue("mix: retained sizes are not the frozen pair");
    }
    let costs = field(mix, "costs", "mix")?
        .as_array()
        .ok_or("mix: costs is not a list")?;
    if costs.len() != CALENDARS {
        return issue(format!("mix: expected {CALENDARS} calendars"));
    }
    let calendars: Vec<Calendar> = serde_json::from_value(Value::Array(costs.clone()))
        .map_err(|error| format!("mix: calendar schema: {error}"))?;
    let mut seen = BTreeSet::new();
    let mut per_size = [0u64; 2];
    for calendar in &calendars {
        let slot = match calendar.pb {
            2 => 0,
            10 => 1,
            other => return issue(format!("mix: unexpected size {other} PB")),
        };
        if calendar.id >= 192 {
            return issue(format!("mix: calendar id {} out of range", calendar.id));
        }
        if !seen.insert((calendar.pb, calendar.id)) {
            return issue(format!(
                "mix: duplicate calendar {} PB id {}",
                calendar.pb, calendar.id
            ));
        }
        if calendar.growth == 0 || calendar.history_bytes / calendar.growth <= model::DAY {
            return issue(format!("mix: calendar {} has no cold history", calendar.id));
        }
        calendar
            .reads_bps
            .checked_sub(calendar.repair_bps)
            .and_then(|value| value.checked_sub(calendar.audit_bps))
            .and_then(|value| value.checked_add(calendar.growth))
            .and_then(|value| value.checked_sub(200 * model::M))
            .ok_or_else(|| format!("mix: calendar {} live reads underflow", calendar.id))?;
        calendar
            .writes_bps
            .checked_sub(calendar.repair_bps)
            .ok_or_else(|| format!("mix: calendar {} live writes underflow", calendar.id))?;
        per_size[slot] += 1;
    }
    if per_size != [192, 192] {
        return issue(format!("mix: per-size calendar counts are {per_size:?}"));
    }
    Ok(calendars)
}

pub(crate) fn verify_repair(repair: &[u8], plan: &Value) -> Result<()> {
    if sha(repair) != plan["repair_sha256"] {
        return issue("repair: digest does not match the frozen plan");
    }
    let value = parse_object(repair, "repair")?;
    if value["schema"] != "qoredb-repair/evidence/v1" {
        return issue("repair: unexpected schema");
    }
    if value["qualification_evidence"] != false {
        return issue("repair: claims qualification evidence");
    }
    if let Some(profile) = value.get("profile")
        && let Some(sizes) = profile.get("sizes_pb")
        && sizes != &json!([2, 10])
    {
        return issue("repair: sizes are not the frozen pair");
    }
    Ok(())
}

pub(crate) fn verify_cost(
    cost: &Value,
    plan: &Value,
    pages_sha: &str,
    ledger_sha: &str,
    bodies: &[u64; 5],
    rows: u64,
) -> Result<()> {
    if cost["schema"] != "qoredb-topology/cost/v1" {
        return issue("cost: unexpected schema");
    }
    if cost["plan_sha256"] != sha(SPEC)
        || cost["mix_sha256"] != plan["mix_sha256"]
        || cost["repair_sha256"] != plan["repair_sha256"]
    {
        return issue("cost: input anchors mismatch");
    }
    if cost["qualification_evidence"] != false {
        return issue("cost: claims qualification evidence");
    }
    if cost["pages_sha256"] != pages_sha {
        return issue("cost: page transcript digest mismatch");
    }
    if cost["ledger_sha256"] != ledger_sha {
        return issue("cost: ledger digest mismatch");
    }
    expect_u64(cost, "rows", rows, "cost")?;
    if cost["bodies"] != json!(bodies) {
        return issue("cost: body fractions disagree with the page transcript");
    }
    Ok(())
}

pub(crate) fn verify_oracle(calendars: &[Calendar], cost: &Value) -> Result<u64> {
    let oracle = field(cost, "oracle", "cost")?
        .as_array()
        .ok_or("cost: oracle is not a list")?;
    if oracle.len() != calendars.len() {
        return issue(format!(
            "cost: oracle has {} entries for {} calendars",
            oracle.len(),
            calendars.len()
        ));
    }
    for (index, calendar) in calendars.iter().enumerate() {
        let limit = ceiling(|body| calendar.lower(body) <= calendar.cap());
        let raw = u64::try_from(calendar.lower(MAX_BODY))?;
        let at = limit
            .map(|body| u64::try_from(calendar.lower(body)))
            .transpose()?;
        let next_body = limit.map_or(Some(0), |body| (body < MAX_BODY).then_some(body + 1));
        let next = next_body
            .map(|body| u64::try_from(calendar.lower(body)))
            .transpose()?;
        let pb = u64::try_from(calendar.pb)?;
        let expected = json!({
            "pb": pb,
            "id": calendar.id,
            "limit": limit,
            "raw": raw,
            "at": at,
            "next": next,
        });
        if oracle[index] != expected {
            return issue(format!(
                "cost: oracle entry {index} disagrees for {} PB id {}",
                calendar.pb, calendar.id
            ));
        }
    }
    Ok(oracle.len() as u64)
}

pub(crate) fn verify_ledger(
    calendars: &[Calendar],
    bodies: &[u64; 5],
    ledger: &[u8],
) -> Result<(u64, u64)> {
    let text =
        std::str::from_utf8(ledger).map_err(|error| format!("ledger: not UTF-8: {error}"))?;
    let mut lines = text.lines();
    let mut rows = 0u64;
    let mut bills = 0u64;
    for calendar in calendars {
        for &layout in &LAYOUTS {
            for &demand in &LOADS {
                for &slow in &[100u128, 25] {
                    let line = lines
                        .next()
                        .ok_or("ledger: fewer rows than the calendar grid")?;
                    let row: Value = serde_json::from_str(line)
                        .map_err(|error| format!("ledger row {rows}: invalid JSON: {error}"))?;
                    let label = format!("ledger row {rows}");
                    let service = Service {
                        p: calendar,
                        layout,
                        slow,
                        demand,
                    };
                    check_row(&row, calendar, layout, demand, slow, &label)?;
                    let limit = ceiling(|body| service.bill(body).blockers == 0);
                    let got_limit = match row.get("limit") {
                        None | Some(Value::Null) => None,
                        Some(value) => Some(u64_of(value, &label)?),
                    };
                    if got_limit != limit {
                        return issue(format!("{label}: ceiling inversion mismatch"));
                    }
                    let at = limit.map(|body| service.bill(body));
                    let next_body = match limit {
                        None => Some(0),
                        Some(body) if body == MAX_BODY => None,
                        Some(body) => Some(body + 1),
                    };
                    let next = next_body.map(|body| service.bill(body));
                    bills += u64::from(check_bill(&row["at"], at.as_ref(), &label, "at")?);
                    bills += u64::from(check_bill(&row["next"], next.as_ref(), &label, "next")?);
                    let samples = row["samples"]
                        .as_array()
                        .ok_or_else(|| format!("{label}: samples is not a list"))?;
                    if samples.len() != bodies.len() {
                        return issue(format!("{label}: wrong sample count"));
                    }
                    for (actual, &body) in samples.iter().zip(bodies.iter()) {
                        if actual != &service.bill(body).value() {
                            return issue(format!("{label}: sample at body {body} mismatch"));
                        }
                        let passes = actual["blockers"].as_u64() == Some(0);
                        let within = limit.is_some_and(|maximum| body <= maximum);
                        if passes != within {
                            return issue(format!("{label}: sample acceptance not monotone"));
                        }
                        bills += 1;
                    }
                    match (limit, &at, &next) {
                        (None, _, Some(bill)) if bill.blockers == 0 => {
                            return issue(format!("{label}: no ceiling but body 0 passes"));
                        }
                        (Some(maximum), Some(bill), _) => {
                            if bill.blockers != 0 {
                                return issue(format!("{label}: ceiling bill is blocked"));
                            }
                            if maximum < MAX_BODY
                                && next.as_ref().is_some_and(|next| next.blockers == 0)
                            {
                                return issue(format!(
                                    "{label}: bill above the ceiling still passes"
                                ));
                            }
                        }
                        _ => {}
                    }
                    rows += 1;
                }
            }
        }
    }
    if lines.next().is_some() {
        return issue("ledger: more rows than the calendar grid");
    }
    Ok((rows, bills))
}
