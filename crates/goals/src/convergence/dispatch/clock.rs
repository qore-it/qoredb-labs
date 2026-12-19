use super::super::{Result, check, invalid};
use serde::Serialize;
use serde_json::{Map, Value, json};

pub(super) const FLIGHTS: [u64; 5] = [0, 500, 1_000, 1_500, 2_000];
pub(super) const DEVICES: [u64; 4] = [0, 16_000, 32_000, 646_641];
pub(super) const LOCALS: [u64; 3] = [0, 50, 100];
pub(super) const ROUND_NS: u64 = 4_000;
pub(super) const GROUP_SAVED_ROUNDS: u64 = 6;
pub(super) const PROBE_DEVICE_NS: u64 = 32_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Schedule {
    Scalar,
    Grouped,
}

impl Schedule {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Scalar => "scalar",
            Self::Grouped => "group7",
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Row {
    pub label: String,
    pub budget_ns: u64,
    pub count: u64,
    pub wire_bytes: u64,
    pub wire_ns: u64,
    pub caller_ns: u64,
    pub saved_ns: u64,
    pub base_ns: u64,
    pub rounds: u64,
    pub grouped_rounds: u64,
    pub dependent: bool,
    pub steady: bool,
}

impl Row {
    pub(super) fn local_ns(&self, pct: u64) -> Result<u64> {
        let value = (u128::from(self.base_ns) * u128::from(pct)).div_ceil(100);
        u64::try_from(value).map_err(|_| invalid("scaled local time overflow"))
    }

    pub(super) fn rounds_for(&self, schedule: Schedule) -> u64 {
        match schedule {
            Schedule::Scalar => self.rounds,
            Schedule::Grouped => self.grouped_rounds,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct Witness {
    pub row: String,
    pub budget_ns: u64,
    pub count: u64,
    pub rounds: u64,
    pub wire_ns: u64,
    pub caller_ns: u64,
    pub local_ns: u64,
    pub base_ns: u64,
    pub unit_ns: u64,
    pub last_ns: Option<u64>,
    pub last_used_ns: Option<u64>,
    pub next_ns: u64,
    pub next_used_ns: u64,
    pub next_excess_ns: u64,
}

#[derive(Clone, Debug)]
pub(super) struct Limit {
    pub max_ns: Option<u64>,
    pub first_failing_row: String,
    pub next_ns: u64,
    pub witness: Witness,
}

pub(super) struct Envelope {
    pub rows: Value,
    pub persistence: Vec<Value>,
    pub flight: Vec<Value>,
    pub dispatch: Vec<Value>,
    pub recorded: Limit,
    pub submitted: Limit,
}

#[derive(Clone, Debug)]
pub(super) struct BoundRow {
    pub label: String,
    pub budget_ns: u64,
    pub count: u64,
    pub rounds: u64,
    pub wire_ns: u64,
    pub caller_ns: u64,
    pub local_ns: u64,
    pub base_ns: u64,
    pub unit_ns: u64,
}

fn to_u64(value: u128, message: &str) -> Result<u64> {
    u64::try_from(value).map_err(|_| invalid(message))
}

fn bound(row: &Row, schedule: Schedule, local_ns: u64, base: u128, unit: u128) -> Result<BoundRow> {
    let rounds = row.rounds_for(schedule);
    Ok(BoundRow {
        label: row.label.clone(),
        budget_ns: row.budget_ns,
        count: row.count,
        rounds,
        wire_ns: row.wire_ns,
        caller_ns: row.caller_ns,
        local_ns,
        base_ns: to_u64(base, "boundary base overflow")?,
        unit_ns: to_u64(unit, "boundary unit overflow")?,
    })
}

pub(super) fn persistence_bound(
    rows: &[Row],
    schedule: Schedule,
    pct: u64,
    flight: u64,
) -> Result<Vec<BoundRow>> {
    rows.iter()
        .map(|row| {
            let local = row.local_ns(pct)?;
            let rounds = row.rounds_for(schedule);
            let total_rounds = u128::from(rounds) * u128::from(row.count);
            let base = u128::from(row.wire_ns)
                + u128::from(row.caller_ns)
                + u128::from(local)
                + 2 * u128::from(flight) * total_rounds;
            bound(row, schedule, local, base, u128::from(row.count))
        })
        .collect()
}

fn flight_bound(rows: &[Row], schedule: Schedule, pct: u64, device: u64) -> Result<Vec<BoundRow>> {
    rows.iter()
        .map(|row| {
            let local = row.local_ns(pct)?;
            let rounds = row.rounds_for(schedule);
            let total_rounds = u128::from(rounds) * u128::from(row.count);
            let base = u128::from(row.wire_ns)
                + u128::from(row.caller_ns)
                + u128::from(local)
                + u128::from(device) * u128::from(row.count);
            bound(row, schedule, local, base, 2 * total_rounds)
        })
        .collect()
}

pub(super) fn dispatch_bound(
    rows: &[Row],
    schedule: Schedule,
    pct: u64,
    flight: u64,
    device: u64,
) -> Result<Vec<BoundRow>> {
    rows.iter()
        .map(|row| {
            let local = row.local_ns(pct)?;
            let rounds = row.rounds_for(schedule);
            let total_rounds = u128::from(rounds) * u128::from(row.count);
            let base = u128::from(row.wire_ns)
                + u128::from(row.caller_ns)
                + u128::from(local)
                + u128::from(device) * u128::from(row.count)
                + 2 * u128::from(flight) * total_rounds;
            bound(row, schedule, local, base, total_rounds)
        })
        .collect()
}

fn used(row: &BoundRow, value: u128) -> u128 {
    u128::from(row.base_ns) + u128::from(row.unit_ns) * value
}

fn fits(rows: &[BoundRow], value: u128) -> bool {
    rows.iter()
        .all(|row| used(row, value) <= u128::from(row.budget_ns))
}

fn search_max(rows: &[BoundRow]) -> Result<Option<u64>> {
    if !fits(rows, 0) {
        return Ok(None);
    }
    let high = rows
        .iter()
        .map(|row| u128::from(row.budget_ns))
        .max()
        .ok_or_else(|| invalid("empty boundary rows"))?
        + 1;
    check(!fits(rows, high), "unbounded boundary")?;
    let (mut low, mut upper) = (0u128, high);
    while low + 1 < upper {
        let mid = low + (upper - low) / 2;
        if fits(rows, mid) {
            low = mid;
        } else {
            upper = mid;
        }
    }
    Ok(Some(to_u64(low, "boundary exceeds u64")?))
}

fn make_witness(row: &BoundRow, last: Option<u64>, next: u64) -> Result<Witness> {
    let last_used = match last {
        Some(value) => Some(to_u64(used(row, u128::from(value)), "used overflow")?),
        None => None,
    };
    let next_used = to_u64(used(row, u128::from(next)), "next used overflow")?;
    check(
        next_used > row.budget_ns,
        "next boundary value does not fail",
    )?;
    if let Some(value) = last_used {
        check(value <= row.budget_ns, "last boundary value does not fit")?;
    }
    Ok(Witness {
        row: row.label.clone(),
        budget_ns: row.budget_ns,
        count: row.count,
        rounds: row.rounds,
        wire_ns: row.wire_ns,
        caller_ns: row.caller_ns,
        local_ns: row.local_ns,
        base_ns: row.base_ns,
        unit_ns: row.unit_ns,
        last_ns: last,
        last_used_ns: last_used,
        next_ns: next,
        next_used_ns: next_used,
        next_excess_ns: next_used - row.budget_ns,
    })
}

fn verify_limit(
    rows: &[BoundRow],
    maximum: Option<u64>,
    index: usize,
    next: u64,
    witness: &Witness,
) -> Result<()> {
    let row = rows
        .get(index)
        .ok_or_else(|| invalid("missing witness row"))?;
    check(
        witness.row == row.label
            && witness.budget_ns == row.budget_ns
            && witness.count == row.count
            && witness.rounds == row.rounds
            && witness.wire_ns == row.wire_ns
            && witness.caller_ns == row.caller_ns
            && witness.local_ns == row.local_ns
            && witness.base_ns == row.base_ns
            && witness.unit_ns == row.unit_ns
            && witness.next_ns == next
            && u128::from(witness.next_used_ns) == used(row, u128::from(next))
            && witness.next_used_ns > row.budget_ns
            && witness.next_excess_ns == witness.next_used_ns - row.budget_ns,
        "altered boundary witness",
    )?;
    if let Some(limit) = maximum {
        check(
            witness.last_ns == Some(limit)
                && witness.last_used_ns
                    == Some(to_u64(used(row, u128::from(limit)), "last used overflow")?),
            "altered last funded value",
        )?;
        for item in rows {
            check(
                used(item, u128::from(limit)) <= u128::from(item.budget_ns),
                "funded boundary row fails",
            )?;
        }
        let first = rows
            .iter()
            .position(|item| used(item, u128::from(next)) > u128::from(item.budget_ns))
            .ok_or_else(|| invalid("missing next failure"))?;
        check(first == index, "first failing row differs")?;
        for item in &rows[..first] {
            check(
                used(item, u128::from(next)) <= u128::from(item.budget_ns),
                "earlier row fails before witness",
            )?;
        }
    } else {
        check(
            witness.last_ns.is_none() && witness.last_used_ns.is_none(),
            "impossible boundary has funded value",
        )?;
        let first = rows
            .iter()
            .position(|item| used(item, 0) > u128::from(item.budget_ns))
            .ok_or_else(|| invalid("missing zero failure"))?;
        check(first == index && next == 0, "zero failure row differs")?;
        for item in &rows[..first] {
            check(
                used(item, 0) <= u128::from(item.budget_ns),
                "earlier row fails at zero",
            )?;
        }
    }
    Ok(())
}

pub(super) fn solve(rows: &[BoundRow]) -> Result<Limit> {
    check(!rows.is_empty(), "empty boundary rows")?;
    for row in rows {
        check(row.unit_ns > 0 && row.count > 0, "zero boundary unit")?;
    }
    let search = search_max(rows)?;
    let mut zero_fail = None;
    let mut best: Option<(u64, usize)> = None;
    for (index, row) in rows.iter().enumerate() {
        if row.base_ns > row.budget_ns {
            if zero_fail.is_none() {
                zero_fail = Some(index);
            }
            continue;
        }
        let ceiling = (row.budget_ns - row.base_ns) / row.unit_ns;
        if best.is_none_or(|(value, _)| ceiling < value) {
            best = Some((ceiling, index));
        }
    }
    if let Some(index) = zero_fail {
        check(search.is_none(), "zero feasibility differs from search")?;
        let witness = make_witness(&rows[index], None, 0)?;
        verify_limit(rows, None, index, 0, &witness)?;
        return Ok(Limit {
            max_ns: None,
            first_failing_row: rows[index].label.clone(),
            next_ns: 0,
            witness,
        });
    }
    let (maximum, index) = best.ok_or_else(|| invalid("missing boundary"))?;
    check(
        search == Some(maximum),
        "direct division and binary search disagree",
    )?;
    let next = maximum
        .checked_add(1)
        .ok_or_else(|| invalid("boundary overflow"))?;
    let witness = make_witness(&rows[index], Some(maximum), next)?;
    verify_limit(rows, Some(maximum), index, next, &witness)?;
    Ok(Limit {
        max_ns: Some(maximum),
        first_failing_row: rows[index].label.clone(),
        next_ns: next,
        witness,
    })
}

fn insert_limit(map: &mut Map<String, Value>, key: &str, limit: &Limit) -> Result<()> {
    map.insert(key.to_string(), json!(limit.max_ns));
    map.insert(
        "first_failing_row".to_string(),
        json!(limit.first_failing_row),
    );
    map.insert("next_ns".to_string(), json!(limit.next_ns));
    map.insert("witness".to_string(), serde_json::to_value(&limit.witness)?);
    Ok(())
}

fn entry(schedule: Schedule, fields: &[(&str, Value)], key: &str, limit: &Limit) -> Result<Value> {
    let mut map = Map::new();
    map.insert("schedule".to_string(), json!(schedule.key()));
    for (name, value) in fields {
        map.insert((*name).to_string(), value.clone());
    }
    insert_limit(&mut map, key, limit)?;
    Ok(Value::Object(map))
}

fn rows_json(rows: &[Row]) -> Result<Value> {
    let mut out = Vec::new();
    for row in rows {
        let mut locals = Map::new();
        for pct in LOCALS {
            locals.insert(pct.to_string(), json!(row.local_ns(pct)?));
        }
        out.push(json!({
            "label": row.label,
            "budget_ns": row.budget_ns,
            "count": row.count,
            "wire_bytes": row.wire_bytes,
            "wire_ns": row.wire_ns,
            "caller_ns": row.caller_ns,
            "saved_ns": row.saved_ns,
            "base_local_ns": row.base_ns,
            "steady": row.steady,
            "dependent_views": row.dependent,
            "rounds_before_grouping": row.rounds,
            "grouped_rounds": row.grouped_rounds,
            "rounds_basis": if row.steady { "per_decision" } else { "steps" },
            "local_ns": locals,
        }));
    }
    Ok(Value::Array(out))
}

pub(super) fn evaluate(rows: &[Row]) -> Result<Envelope> {
    check(rows.len() == 14, "wrong scan charge count")?;
    let recorded = solve(&persistence_bound(rows, Schedule::Scalar, 100, 2_000)?)?;
    let submitted = solve(&persistence_bound(rows, Schedule::Grouped, 100, 2_000)?)?;

    let mut persistence = vec![];
    for schedule in [Schedule::Scalar, Schedule::Grouped] {
        for flight in FLIGHTS {
            for pct in LOCALS {
                let limit = solve(&persistence_bound(rows, schedule, pct, flight)?)?;
                let credible = pct > 0 && flight > 0 && limit.max_ns.is_some_and(|value| value > 0);
                let fields = [
                    ("flight_ns", json!(flight)),
                    ("local_pct", json!(pct)),
                    ("hypothetical_zero_service", json!(pct == 0)),
                    ("zero_flight", json!(flight == 0)),
                    ("positive_prices", json!(credible)),
                ];
                persistence.push(entry(schedule, &fields, "max_persistence_ns", &limit)?);
            }
        }
    }

    let mut flight_out = vec![];
    for schedule in [Schedule::Scalar, Schedule::Grouped] {
        for device in DEVICES {
            for pct in LOCALS {
                let limit = solve(&flight_bound(rows, schedule, pct, device)?)?;
                let credible = pct > 0 && device > 0 && limit.max_ns.is_some_and(|value| value > 0);
                let fields = [
                    ("device_ns", json!(device)),
                    ("local_pct", json!(pct)),
                    ("hypothetical_zero_service", json!(pct == 0)),
                    ("zero_protected_time", json!(device == 0)),
                    ("positive_prices", json!(credible)),
                ];
                flight_out.push(entry(schedule, &fields, "max_flight_ns", &limit)?);
            }
        }
    }

    let mut dispatch = vec![];
    for schedule in [Schedule::Scalar, Schedule::Grouped] {
        for flight in FLIGHTS {
            for device in DEVICES {
                for pct in LOCALS {
                    let limit = solve(&dispatch_bound(rows, schedule, pct, flight, device)?)?;
                    let credible = pct > 0
                        && flight > 0
                        && device > 0
                        && limit.max_ns.is_some_and(|value| value > 0);
                    let fields = [
                        ("flight_ns", json!(flight)),
                        ("device_ns", json!(device)),
                        ("local_pct", json!(pct)),
                        ("hypothetical_zero_service", json!(pct == 0)),
                        ("zero_flight", json!(flight == 0)),
                        ("zero_protected_time", json!(device == 0)),
                        ("positive_prices", json!(credible)),
                    ];
                    dispatch.push(entry(schedule, &fields, "max_dispatch_ns", &limit)?);
                }
            }
        }
    }

    Ok(Envelope {
        rows: rows_json(rows)?,
        persistence,
        flight: flight_out,
        dispatch,
        recorded,
        submitted,
    })
}
