//! Row-by-row comparison against the independent ledger allocation.

use crate::grid;
use crate::model::{self, BillVal, CardVal, LimitsVal, M};
use qoredb_goals::frontier_space::{Design, Plan, Row, Scenario};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::Debug;

pub const FIRST_UNIT: u128 = 500 * M;
const SHOWN_ISSUES: usize = 24;

#[derive(Default)]
pub struct Issues {
    pub total: u64,
    pub shown: Vec<String>,
}

impl Issues {
    pub fn note(&mut self, message: String) {
        self.total += 1;
        if self.shown.len() < SHOWN_ISSUES {
            self.shown.push(message);
        }
    }

    pub fn same<T: PartialEq + Debug>(&mut self, ctx: &str, name: &str, got: T, want: T) {
        if got != want {
            self.note(format!("{ctx}: {name} got {got:?}, ledger {want:?}"));
        }
    }
}

#[derive(Default)]
pub struct Tally {
    pub rows: u64,
    pub mismatched: u64,
    pub limits: u64,
    pub cards: u64,
    pub bills: u64,
    pub floors: u64,
    pub fits: u64,
    pub ppm: u64,
    pub qps: u64,
    pub cold: [u64; 5],
    pub cached: [u64; 5],
}

pub struct Check {
    pub issues: Issues,
    pub tally: Tally,
    pub rows: u64,
}

struct Sink<'a> {
    issues: &'a mut Issues,
    tally: &'a mut Tally,
}

struct Case<'a> {
    plan: &'a Plan,
    row: &'a Row,
    expected: (Scenario, Design),
    card: CardVal,
    limits: LimitsVal,
    bill: BillVal,
    ctx: &'a str,
    issues: &'a mut Issues,
    tally: &'a mut Tally,
}

pub fn check_row(
    plan: &Plan,
    row: &Row,
    expected: (Scenario, Design),
    ctx: &str,
    issues: &mut Issues,
    tally: &mut Tally,
) {
    Case::new(plan, row, expected, ctx, issues, tally).check();
}

impl<'a> Case<'a> {
    fn new(
        plan: &'a Plan,
        row: &'a Row,
        expected: (Scenario, Design),
        ctx: &'a str,
        issues: &'a mut Issues,
        tally: &'a mut Tally,
    ) -> Self {
        let (s, d) = expected;
        let card = model::card(plan, s, d);
        let limits = model::limits(plan, s, M);
        let bill = model::bill(plan, s, d, &card, limits, false);
        Self {
            plan,
            row,
            expected,
            card,
            limits,
            bill,
            ctx,
            issues,
            tally,
        }
    }

    fn check(mut self) {
        let before = self.issues.total;
        let (s, d) = self.expected;
        self.issues.same(self.ctx, "scenario", self.row.scenario, s);
        self.issues.same(self.ctx, "design", self.row.design, d);
        self.issues.same(
            self.ctx,
            "raw_floor",
            self.row.raw_floor,
            model::raw_floor(self.plan, s),
        );
        self.compare_limits();
        self.compare_bill();
        self.compare_card();
        if self.row.card.repair < FIRST_UNIT {
            self.issues.note(format!(
                "{}: repair {} is below the first-unit requirement",
                self.ctx, self.row.card.repair
            ));
        }
        for index in 0..5 {
            self.check_fit(index, self.card.point_cold, "cold");
        }
        for index in 0..5 {
            self.check_fit(index, self.card.point_cached, "cached");
        }
        self.tally.rows += 1;
        if self.issues.total > before {
            self.tally.mismatched += 1;
        }
    }

    fn compare_limits(&mut self) {
        let (got, want) = (self.row.limits, self.limits);
        self.issues
            .same(self.ctx, "limits.pool", got.pool, want.pool);
        self.issues
            .same(self.ctx, "limits.source", got.source, want.source);
        self.issues
            .same(self.ctx, "limits.link", got.link, want.link);
        self.issues
            .same(self.ctx, "limits.slow", got.slow, want.slow);
        self.issues
            .same(self.ctx, "limits.ingress", got.ingress, want.ingress);
        self.issues
            .same(self.ctx, "limits.target", got.target, want.target);
        self.tally.limits += 1;
    }

    fn compare_bill(&mut self) {
        let (got, want) = (self.row.bill, self.bill);
        self.issues
            .same(self.ctx, "bill.fast_link", got.fast_link, want.fast_link);
        self.issues
            .same(self.ctx, "bill.slow_link", got.slow_link, want.slow_link);
        self.issues
            .same(self.ctx, "bill.ingress", got.ingress, want.ingress);
        self.issues
            .same(self.ctx, "bill.target", got.target, want.target);
        self.issues.same(self.ctx, "bill.pool", got.pool, want.pool);
        self.issues
            .same(self.ctx, "bill.source", got.source, want.source);
        self.issues.same(
            self.ctx,
            "bill.shared_read",
            got.shared_read,
            want.shared_read,
        );
        self.issues
            .same(self.ctx, "bill.donors", got.donors, want.donors);
        self.tally.bills += 1;
    }

    fn compare_card(&mut self) {
        let (got, want) = (&self.row.card, &self.card);
        self.issues.same(
            self.ctx,
            "card.flow.positions",
            got.flow.positions,
            want.flow.positions,
        );
        self.issues.same(
            self.ctx,
            "card.flow.versions",
            got.flow.versions,
            want.flow.versions,
        );
        self.issues.same(
            self.ctx,
            "card.flow.private",
            got.flow.private,
            want.flow.private,
        );
        self.issues.same(
            self.ctx,
            "card.flow.rejected",
            got.flow.rejected,
            want.flow.rejected,
        );
        self.issues
            .same(self.ctx, "card.flow.bulk", got.flow.bulk, want.flow.bulk);
        self.issues
            .same(self.ctx, "card.flow.base", got.flow.base, want.flow.base);
        self.issues
            .same(self.ctx, "card.full_terms", got.full_terms, want.full_terms);
        self.issues
            .same(self.ctx, "card.indexed", got.indexed, want.indexed);
        self.issues
            .same(self.ctx, "card.stream", got.stream, want.stream);
        self.issues
            .same(self.ctx, "card.cold_bps", got.cold_bps, want.cold_bps);
        self.issues
            .same(self.ctx, "card.hot_bytes", got.hot_bytes, want.hot_bytes);
        self.issues
            .same(self.ctx, "card.cold_bytes", got.cold_bytes, want.cold_bytes);
        self.issues.same(
            self.ctx,
            "card.share_bytes",
            got.share_bytes,
            want.share_bytes,
        );
        self.issues
            .same(self.ctx, "card.stored", got.stored, want.stored);
        self.issues
            .same(self.ctx, "card.space", got.space, want.space);
        self.issues.same(
            self.ctx,
            "card.rotating_space",
            got.rotating_space,
            want.rotating_space,
        );
        self.issues
            .same(self.ctx, "card.map_bytes", got.map_bytes, want.map_bytes);
        self.issues
            .same(self.ctx, "card.lookups", got.lookups, want.lookups);
        self.issues
            .same(self.ctx, "card.misses", got.misses, want.misses);
        self.issues
            .same(self.ctx, "card.point_cold", got.point_cold, want.point_cold);
        self.issues.same(
            self.ctx,
            "card.point_cached",
            got.point_cached,
            want.point_cached,
        );
        self.issues
            .same(self.ctx, "card.range", got.range, want.range);
        self.issues.same(self.ctx, "card.scan", got.scan, want.scan);
        self.issues
            .same(self.ctx, "card.ranked", got.ranked, want.ranked);
        self.issues
            .same(self.ctx, "card.archive", got.archive, want.archive);
        self.issues
            .same(self.ctx, "card.audit", got.audit, want.audit);
        self.issues
            .same(self.ctx, "card.hot_repair", got.hot_repair, want.hot_repair);
        self.issues.same(
            self.ctx,
            "card.cold_repair",
            got.cold_repair,
            want.cold_repair,
        );
        self.issues
            .same(self.ctx, "card.repair", got.repair, want.repair);
        self.issues
            .same(self.ctx, "card.rewrite", got.rewrite, want.rewrite);
        self.issues
            .same(self.ctx, "card.abandoned", got.abandoned, want.abandoned);
        self.issues.same(
            self.ctx,
            "card.rotate_read",
            got.rotate_read,
            want.rotate_read,
        );
        self.issues.same(
            self.ctx,
            "card.rotate_write",
            got.rotate_write,
            want.rotate_write,
        );
        self.tally.cards += 1;
        self.tally.floors += 1;
    }

    fn check_fit(&mut self, index: usize, point: u128, side: &str) {
        let (plan, s, d) = (self.plan, self.row.scenario, self.row.design);
        let got = if side == "cold" {
            self.row.cold[index]
        } else {
            self.row.cached[index]
        };
        let label = format!("{} {side} {}", self.ctx, model::COVERAGE[index]);
        let meter = model::Meter {
            plan,
            s,
            d,
            card: &self.card,
        };
        let probe = model::Probe { index, point };
        let covered = model::coverage(d, index);
        let cost = model::query_cost(d, &self.card, index);
        let search = (plan.search_qps * cost).div_ceil(model::QUERY_PARTS);
        let nominal = meter.outcome(probe, M, plan.search_qps);
        let base = model::bill(
            plan,
            s,
            d,
            &self.card,
            model::limits(plan, s, M),
            index == 3,
        );
        let mut sink = Sink {
            issues: &mut *self.issues,
            tally: &mut *self.tally,
        };
        sink.issues
            .same(&label, "covered", u128::from(got.covered), covered);
        sink.issues.same(&label, "search", got.search, search);
        sink.issues.same(&label, "pool", got.pool, nominal.pool);
        sink.issues
            .same(&label, "source", got.source, nominal.source);
        sink.issues.same(
            &label,
            "failed",
            u128::from(got.failed),
            u128::from(nominal.failed),
        );
        audit_scale(&meter, probe, &label, got.min_ppm, &mut sink);
        audit_rate(
            &meter,
            probe,
            &label,
            got.max_qps,
            &nominal,
            &base,
            &mut sink,
        );
        sink.tally.fits += 1;
        let fits = nominal.failed == 0;
        let slot = if side == "cold" {
            &mut sink.tally.cold[index]
        } else {
            &mut sink.tally.cached[index]
        };
        *slot += u64::from(fits);
    }
}

fn audit_scale(
    meter: &model::Meter,
    probe: model::Probe,
    label: &str,
    declared: u128,
    sink: &mut Sink,
) {
    let Some(ppm) = meter.min_ppm(probe) else {
        sink.issues.note(format!(
            "{label}: no common provision scale fits within {} ppm",
            model::MAX_PPM
        ));
        return;
    };
    sink.issues.same(label, "min_ppm", declared, ppm);
    let at = meter.outcome(probe, ppm, meter.plan.search_qps);
    if at.failed != 0 {
        sink.issues.note(format!(
            "{label}: declared minimum {ppm} ppm does not fit ({:#04x})",
            at.failed
        ));
    }
    let lower = ppm.saturating_sub(1);
    let below = meter.outcome(probe, lower, meter.plan.search_qps);
    if below.failed == 0 {
        sink.issues
            .note(format!("{label}: lower scale {lower} ppm already fits"));
    }
    sink.tally.ppm += 1;
}

fn audit_rate(
    meter: &model::Meter,
    probe: model::Probe,
    label: &str,
    declared: Option<u128>,
    nominal: &model::Outcome,
    base: &BillVal,
    sink: &mut Sink,
) {
    let expected = meter.max_qps(probe, base, nominal);
    sink.issues.same(label, "max_qps", declared, expected);
    match expected {
        Some(qps) => {
            let at = meter.outcome(probe, M, qps);
            if at.failed != 0 {
                sink.issues.note(format!(
                    "{label}: max_qps {qps} does not fit ({:#04x})",
                    at.failed
                ));
            }
            let next = meter.outcome(probe, M, qps + 1).failed;
            if next == 0 {
                sink.issues
                    .note(format!("{label}: search rate {} also fits", qps + 1));
            } else if (next & 3) == 0 {
                sink.issues.note(format!(
                    "{label}: rate {} fails on {next:#04x}, not pool or source",
                    qps + 1
                ));
            }
        }
        None => {
            let zero = meter.outcome(probe, M, 0);
            if zero.failed == 0 {
                sink.issues.note(format!(
                    "{label}: zero search rate fits but max_qps is null"
                ));
            }
        }
    }
    sink.tally.qps += 1;
}

fn parse_row(line: &str) -> Result<Row, Box<dyn Error>> {
    let mut value: Value = serde_json::from_str(line)?;
    for side in ["cold", "cached"] {
        if let Some(fits) = value.get_mut(side).and_then(Value::as_array_mut) {
            for fit in fits {
                if let Some(object) = fit.as_object_mut() {
                    object.entry("max_qps").or_insert(Value::Null);
                }
            }
        }
    }
    Ok(serde_json::from_value(value)?)
}

pub fn verify(plan: &Plan, text: &str, grid: &BTreeMap<String, (Scenario, Design)>) -> Check {
    let mut issues = Issues::default();
    let mut tally = Tally::default();
    let mut seen = BTreeSet::new();
    let mut rows = 0u64;
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        if line.trim().is_empty() {
            issues.note(format!("line {number}: empty JSONL record"));
            continue;
        }
        let row = match parse_row(line) {
            Ok(row) => row,
            Err(error) => {
                issues.note(format!("line {number}: unreadable row: {error}"));
                continue;
            }
        };
        rows += 1;
        let key = grid::key(row.scenario, row.design);
        let Some(&expected) = grid.get(&key) else {
            issues.note(format!(
                "line {number}: unexpected scenario and design {key}"
            ));
            continue;
        };
        if !seen.insert(key.clone()) {
            issues.note(format!("line {number}: duplicate row {key}"));
        }
        let ctx = format!("line {number} {key}");
        check_row(plan, &row, expected, &ctx, &mut issues, &mut tally);
    }
    if let Some(first) = grid.keys().find(|key| !seen.contains(*key)) {
        let missing = grid.keys().filter(|key| !seen.contains(*key)).count();
        issues.note(format!(
            "{missing} expected rows are missing from the ledger, first {first}"
        ));
    }
    Check {
        issues,
        tally,
        rows,
    }
}
