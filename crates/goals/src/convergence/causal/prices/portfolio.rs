//! D074: finite conditional price adapter over D073 View/Fields and D070 cold.
use super::{
    D070_CALENDARS, D070_ORDER_BPS, D070_PROJECTION, DECISIONS_PER_S, EXTENT_BYTES,
    INHERITED_HOT_CAP, LAYOUT_SPACE_SHA256, LOCAL_NS, ORDER_EXTRA_BPS, PRICES_SHA256, SEAL_PERIOD,
    VOTE_NS,
    address::Reader,
    check, clock, cold, input,
    input::{GridPoint, LayoutData, Row},
    invalid, upstream,
};
pub mod inventory;
use crate::{
    GoalError,
    canonical::{digest_of, sha256_hex},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Serialize)]
pub struct Cost {
    pub fields: bool,
    pub fold: bool,
    pub rounds: u64,
    pub extra_wire: u64,
    pub extra_pass: u64,
    pub extra_bodies: u64,
    pub stages: u64,
    pub hot_bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Quote {
    pub fits: usize,
    pub best_margin_ns: i64,
    pub witness: Value,
    pub cold: Value,
}

#[derive(Clone)]
struct ColdInfo {
    link_fits: BTreeMap<u64, bool>,
    compact: Value,
}

struct EvalRow {
    label: String,
    pending: bool,
    late: bool,
    budget: u64,
    count: u64,
    h: u64,
    work: u64,
    online: u64,
    slope: i128,
    time0: Vec<i128>,
    cpu0: Vec<i128>,
}

struct CaseRows {
    early: Vec<EvalRow>,
    late: Vec<EvalRow>,
    points: Vec<GridPoint>,
}

struct Profile {
    cases: BTreeMap<(u64, bool), CaseRows>,
}

pub struct Book {
    profiles: [Profile; 2],
    priced: Vec<u8>,
    cold: BTreeMap<u64, ColdInfo>,
    quotes: BTreeMap<Cost, Quote>,
}

fn as_i128(value: u128, what: &str) -> Result<i128, GoalError> {
    i128::try_from(value).map_err(|_| invalid(what))
}

fn as_u64(value: u128, what: &str) -> Result<u64, GoalError> {
    u64::try_from(value).map_err(|_| invalid(what))
}

fn cold_at(priced: &[u8], wire: u64) -> Result<ColdInfo, GoalError> {
    let extra = u128::from(wire)
        .checked_mul(u128::from(DECISIONS_PER_S))
        .and_then(|n| n.checked_add(u128::from(ORDER_EXTRA_BPS)))
        .ok_or_else(|| invalid("extra wire order overflow"))?;
    let report = upstream::lifecycle::price_with_order(
        priced,
        D070_PROJECTION,
        as_u64(extra, "extra wire order overflow")?,
    )?;
    check(
        report["schema"] == "qoredb-goals/upstream-lifecycle/v1",
        "changed lifecycle cold schema",
    )?;
    let wire_bps = u128::from(wire)
        .checked_mul(u128::from(DECISIONS_PER_S))
        .ok_or_else(|| invalid("expected order overflow"))?;
    let expected_order = u128::from(D070_ORDER_BPS)
        .checked_add(wire_bps)
        .ok_or_else(|| invalid("expected order overflow"))?;
    check(
        report["order"].as_u64() == Some(as_u64(expected_order, "order overflow")?),
        "cold order did not charge extra wire",
    )?;
    let links = report["links"]
        .as_array()
        .ok_or_else(|| invalid("missing cold links"))?;
    check(links.len() == 2, "changed cold link count")?;
    let mut fits = BTreeMap::new();
    let mut compact_links = Vec::with_capacity(2);
    for (index, link) in links.iter().enumerate() {
        let g = link["g"]
            .as_u64()
            .ok_or_else(|| invalid("missing cold g"))?;
        let route = link["route"]
            .as_str()
            .ok_or_else(|| invalid("missing cold route"))?;
        let link_fits = link["fits"]
            .as_bool()
            .ok_or_else(|| invalid("missing cold link fit"))?;
        check(
            (g == 50 && route == "one-cycle" && index == 0)
                || (g == 100 && route == "two-fixed" && index == 1),
            "changed cold link binding",
        )?;
        check(fits.insert(g, link_fits).is_none(), "duplicate cold link")?;
        let points = link["points"]
            .as_array()
            .ok_or_else(|| invalid("missing cold allocations"))?;
        check(points.len() == 3, "changed cold allocation count")?;
        let expected = [(2u64, 11u64), (3, 8), (6, 4)];
        let mut allocations = Vec::with_capacity(3);
        for (point, (owners, lanes)) in points.iter().zip(expected) {
            check(
                point["owners"].as_u64() == Some(owners) && point["lanes"].as_u64() == Some(lanes),
                "changed cold allocation",
            )?;
            let point_fit = point["fits"]
                .as_bool()
                .ok_or_else(|| invalid("missing allocation fit"))?;
            check(point_fit == link_fits, "mixed cold allocation fit")?;
            let first_pct = match &point["first_pct"] {
                Value::Null => None,
                value => Some(
                    value
                        .as_u64()
                        .ok_or_else(|| invalid("invalid first fit percentage"))?,
                ),
            };
            check(
                first_pct.is_some() == point_fit && point["first_fit"].is_null() != point_fit,
                "cold first fit disagrees with fit verdict",
            )?;
            let witness = &point["witness"];
            check(
                witness["fits"].as_bool() == Some(false),
                "missing cold failure witness",
            )?;
            let observations = witness["observations"]
                .as_array()
                .ok_or_else(|| invalid("missing cold observations"))?;
            check(
                observations.len() == 7
                    && observations
                        .iter()
                        .zip(D070_CALENDARS)
                        .all(|(row, name)| row["scenario"] == name),
                "changed seven cold calendars",
            )?;
            let failed = witness["failed_scenarios"]
                .as_array()
                .ok_or_else(|| invalid("missing cold failed scenarios"))?;
            check(!failed.is_empty(), "empty cold failure witness")?;
            let failure = json!({
                "kind": witness["kind"], "pct": witness["pct"], "scenario": witness["scenario"],
                "scenario_index": witness["scenario_index"], "mask": witness["mask"],
                "reason": witness["reason"], "failed_scenarios": witness["failed_scenarios"],
            });
            allocations.push(json!({
                "owners": owners, "lanes": lanes, "first_pct": first_pct, "failure": failure,
            }));
        }
        compact_links
            .push(json!({"g": g, "route": route, "fits": link_fits, "allocations": allocations}));
    }
    Ok(ColdInfo {
        link_fits: fits,
        compact: json!({"calendars": D070_CALENDARS, "order": expected_order, "links": compact_links}),
    })
}

fn build_rows(
    original: &[Row],
    points: &[GridPoint],
    reader: Reader,
    base: &cold::Cold,
) -> Result<Vec<EvalRow>, GoalError> {
    let mut out = Vec::with_capacity(original.len());
    for source in original {
        let row = reader.row(source)?;
        let h = row.h;
        let online = row
            .online
            .checked_sub(4u64.checked_mul(h).ok_or_else(|| invalid("H overflow"))?)
            .ok_or_else(|| invalid("stream online below 4H"))?;
        let count = u128::from(row.count);
        let seals = count.div_ceil(u128::from(SEAL_PERIOD));
        let slope = as_i128(count + seals, "slope overflow")?;
        let mut time0 = Vec::with_capacity(points.len());
        let mut cpu0 = Vec::with_capacity(points.len());
        for point in points {
            let (time, cpu, d, e) = clock::coefficients(&row, point, base, clock::Arm::Stream, 0)?;
            check(
                d == count + seals && e == 2 * d,
                "changed protection charges",
            )?;
            time0.push(as_i128(time, "row elapsed overflow")?);
            cpu0.push(as_i128(cpu, "row CPU overflow")?);
        }
        out.push(EvalRow {
            label: row.label,
            pending: row.pending,
            late: row.late,
            budget: row.budget,
            count: row.count,
            h,
            work: row.work,
            online,
            slope,
            time0,
            cpu0,
        });
    }
    Ok(out)
}

fn build_profile(
    data: &LayoutData,
    reader: Reader,
    base: &cold::Cold,
) -> Result<Profile, GoalError> {
    let mut cases = BTreeMap::new();
    for (&(g, pending), case) in &data.cases {
        check(
            case.early.len() == 14 && case.late.len() == 14 && case.points.len() == 144,
            "changed address case cardinality",
        )?;
        cases.insert(
            (g, pending),
            CaseRows {
                early: build_rows(&case.early, &case.points, reader, base)?,
                late: build_rows(&case.late, &case.points, reader, base)?,
                points: case.points.clone(),
            },
        );
    }
    Ok(Profile { cases })
}

fn validate(cost: Cost) -> Result<(), GoalError> {
    check(cost.extra_wire <= 65_536, "extra_wire exceeds 65536")?;
    check(cost.extra_pass <= 1_048_576, "extra_pass exceeds 1048576")?;
    check(cost.extra_bodies <= 16, "extra_bodies exceeds 16")?;
    check(cost.rounds <= 8, "rounds exceeds 8")?;
    check(cost.stages <= 8, "stages exceeds 8")?;
    check(cost.hot_bytes <= 65_536, "hot_bytes exceeds 65536")?;
    Ok(())
}

impl Book {
    pub fn new(layout: &Value, priced: &[u8]) -> Result<Self, GoalError> {
        check(
            digest_of(layout)? == LAYOUT_SPACE_SHA256,
            "changed layout space",
        )?;
        check(sha256_hex(priced) == PRICES_SHA256, "changed D063 prices")?;
        let data = input::parse_layout(layout)?;
        let base = cold::reprice(priced)?;
        let profiles = [
            build_profile(&data, Reader::View, &base)?,
            build_profile(&data, Reader::Fields, &base)?,
        ];
        Ok(Self {
            profiles,
            priced: priced.to_vec(),
            cold: BTreeMap::new(),
            quotes: BTreeMap::new(),
        })
    }

    fn cached_cold(&mut self, wire: u64) -> Result<ColdInfo, GoalError> {
        if let Some(info) = self.cold.get(&wire) {
            return Ok(info.clone());
        }
        let info = cold_at(&self.priced, wire)?;
        self.cold.insert(wire, info.clone());
        Ok(info)
    }

    pub fn quote(&mut self, cost: Cost) -> Result<Quote, GoalError> {
        validate(cost)?;
        if let Some(quote) = self.quotes.get(&cost) {
            return Ok(quote.clone());
        }
        let cold = self.cached_cold(cost.extra_wire)?;
        let mut quote = Quote {
            fits: 0,
            best_margin_ns: i64::MIN,
            witness: Value::Null,
            cold: cold.compact.clone(),
        };
        let stock_fits = EXTENT_BYTES
            .checked_mul(2)
            .and_then(|bytes| bytes.checked_add(cost.hot_bytes))
            .is_some_and(|bytes| bytes <= INHERITED_HOT_CAP);
        if !stock_fits {
            self.quotes.insert(cost, quote.clone());
            return Ok(quote);
        }
        let profile = &self.profiles[usize::from(cost.fields)];
        let mut best: Option<(i128, Value)> = None;
        let delta_turns = i128::from(cost.rounds) - i128::from(cost.fold);
        let stages = i128::from(cost.stages);
        for g in [50u64, 100] {
            if cold.link_fits.get(&g) != Some(&true) {
                continue;
            }
            let case0 = profile
                .cases
                .get(&(g, false))
                .ok_or_else(|| invalid("missing scalar address case"))?;
            let points = &case0.points;
            let mut rows = Vec::with_capacity(56);
            for pending in [false, true] {
                let case = profile
                    .cases
                    .get(&(g, pending))
                    .ok_or_else(|| invalid("missing address case"))?;
                check(
                    case.points == *points && case.early.len() == 14 && case.late.len() == 14,
                    "changed address case points",
                )?;
                rows.extend(case.early.iter());
                rows.extend(case.late.iter());
            }
            let wire_ns = u128::from(cost.extra_wire) * 8;
            let wire_t = as_i128(wire_ns.div_ceil(u128::from(g)), "wire overflow")?;
            let mut coeffs: Vec<(i128, i128, i128, i128, i128, i128)> =
                Vec::with_capacity(rows.len());
            for (index, point) in points.iter().enumerate() {
                let rate = u128::from(point.bytes_ns);
                let write = u128::from(point.write_ns);
                let flight = u128::from(point.flight_ns);
                coeffs.clear();
                for row in &rows {
                    let pass_bytes = u128::from(cost.extra_pass)
                        + u128::from(cost.extra_bodies) * u128::from(row.h);
                    let pass_t = as_i128(pass_bytes.div_ceil(rate), "extra pass overflow")?;
                    let count = i128::from(row.count);
                    let write_elapsed =
                        delta_turns * as_i128(2 * flight + write, "write elapsed overflow")?;
                    let write_cpu = delta_turns * as_i128(4 * write, "write CPU overflow")?;
                    let time0 = row.time0[index] + count * (write_elapsed + wire_t + pass_t);
                    let cpu0 = row.cpu0[index] + count * (write_cpu + pass_t);
                    let slope = row.slope + stages * count;
                    coeffs.push((
                        time0,
                        cpu0,
                        count,
                        slope,
                        i128::from(row.budget),
                        i128::from(row.budget) * 4,
                    ));
                }
                let vote = i128::from(VOTE_NS[0]);
                let local = i128::from(LOCAL_NS[0]);
                let mut margin = i128::MAX;
                let mut bind = 0usize;
                for (row_index, &(time0, cpu0, count, slope, budget, cpu_budget)) in
                    coeffs.iter().enumerate()
                {
                    let time = time0 + count * vote + slope * local;
                    let cpu = cpu0 + 2 * slope * local;
                    let row_margin = (budget - time)
                        .div_euclid(count)
                        .min((cpu_budget - cpu).div_euclid(count));
                    if row_margin < margin {
                        margin = row_margin;
                        bind = row_index;
                    }
                }
                if best.as_ref().is_none_or(|(old, _)| margin > *old) {
                    let (time0, cpu0, count, slope, _, _) = coeffs[bind];
                    let time = time0 + count * vote + slope * local;
                    let cpu = cpu0 + 2 * slope * local;
                    let row = rows[bind];
                    let witness = json!({
                        "label": row.label,
                        "loss": if row.late { "late" } else { "early" },
                        "late": row.late,
                        "g": g,
                        "pending": row.pending,
                        "tuple": [point.check_ns, point.write_ns, point.bytes_ns, point.flight_ns],
                        "vote_ns": VOTE_NS[0],
                        "local_ns": LOCAL_NS[0],
                        "count": row.count,
                        "budget_ns": row.budget,
                        "cpu_budget_ns": row.budget.checked_mul(4).ok_or_else(|| invalid("CPU budget overflow"))?,
                        "time_ns": i64::try_from(time).map_err(|_| invalid("time overflow"))?,
                        "cpu_ns": i64::try_from(cpu).map_err(|_| invalid("cpu overflow"))?,
                        "margin_ns": i64::try_from(margin).map_err(|_| invalid("margin overflow"))?,
                        "work": row.work,
                        "online": row.online,
                    });
                    best = Some((margin, witness));
                }
                for &local_u in &LOCAL_NS {
                    let local = i128::from(local_u);
                    if coeffs.iter().any(|&(_, cpu0, _, slope, _, cpu_budget)| {
                        cpu0 + 2 * slope * local > cpu_budget
                    }) {
                        break;
                    }
                    let mut any = false;
                    for &vote_u in &VOTE_NS {
                        let vote = i128::from(vote_u);
                        if !coeffs.iter().all(|&(time0, _, count, slope, budget, _)| {
                            time0 + count * vote + slope * local <= budget
                        }) {
                            break;
                        }
                        quote.fits += 1;
                        any = true;
                    }
                    if !any {
                        break;
                    }
                }
            }
        }
        if let Some((margin, witness)) = best {
            quote.best_margin_ns = i64::try_from(margin).map_err(|_| invalid("margin overflow"))?;
            quote.witness = witness;
        }
        self.quotes.insert(cost, quote.clone());
        Ok(quote)
    }
}
