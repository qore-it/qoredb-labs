//! Arithmetic and tamper tests for the independent audit.

use crate::{audit, grid, model};
use audit::{Issues, Tally};
use qoredb_goals::frontier_space::{
    Architecture, Bill, Card, Design, Fit, Flow, Limits, Placement, Plan, Row, Scenario, Terms,
};
use serde_json::Value;
use std::collections::BTreeMap;

const PLAN: &str = r#"{
  "schema":"qoredb-goals/frontier-space/v1",
  "task":{"task":"qoredb.multi-pb","failure_family":"joint-architecture-frontier"},
  "previous_sha256":"e7c2a5db7ae006e977863ac16f85a7431d9f3589494db87a3392d921e2cc8cab",
  "payload_bps":100000000,
  "sizes_pb":[2],
  "mix_small":[200],
  "modes":["Pipeline","Mixed","Turn"],
  "width":8,
  "reserve_pct":20,
  "pending_bytes":1000000,
  "hot_seconds":86400,
  "repair_seconds":604800,
  "audit_seconds":2592000,
  "shift_seconds":86400,
  "rewrite_ppm_day":1000,
  "erase_ppm_day":100,
  "abandoned_ppm":10000,
  "evidence_bytes":128,
  "version_bytes":32,
  "private_bytes":128,
  "workload":{"bytes":724992,"versions":1536,"postings":9214,"vocabulary":1839,"literal_bytes":650631},
  "posting_bytes":12,
  "term_bytes":16,
  "scope_runs":128,
  "docs_per_run":512,
  "visible_bytes":16,
  "point_bps":200000000,
  "range_bps":64000000,
  "search_qps":100,
  "rank_top":10,
  "resident_bytes":2048000000000,
  "pool_bps_pb":5000000000,
  "source_bps_pb":1600000000,
  "link_bps_pb":1000000000,
  "ingress_bps_pb":2250000000,
  "target_bps_pb":2400000000,
  "bulk_ns":[13172],
  "index_bytes_ns":8,
  "seal_ns":[0],
  "flight_ns":[0],
  "decision_cpu_ns":2000,
  "probe_ns":32000,
  "qualification_evidence":false
}"#;

fn plan() -> Plan {
    Plan::parse(PLAN.as_bytes()).expect("synthetic plan")
}

fn case() -> (Scenario, Design) {
    (
        Scenario {
            small: 200,
            private: false,
            pb: 2,
            placement: Placement::Three,
            helper_pct: 100,
        },
        Design {
            architecture: Architecture::Twin,
            terms: Terms::Literal,
            indexed: 8,
        },
    )
}

fn to_flow(value: model::FlowVal) -> Flow {
    Flow {
        positions: value.positions,
        versions: value.versions,
        private: value.private,
        rejected: value.rejected,
        bulk: value.bulk,
        base: value.base,
    }
}

fn to_limits(value: model::LimitsVal) -> Limits {
    Limits {
        pool: value.pool,
        source: value.source,
        link: value.link,
        slow: value.slow,
        ingress: value.ingress,
        target: value.target,
    }
}

fn to_bill(value: model::BillVal) -> Bill {
    Bill {
        fast_link: value.fast_link,
        slow_link: value.slow_link,
        ingress: value.ingress,
        target: value.target,
        pool: value.pool,
        source: value.source,
        shared_read: value.shared_read,
        donors: value.donors,
    }
}

fn to_card(value: &model::CardVal) -> Card {
    Card {
        flow: to_flow(value.flow),
        full_terms: value.full_terms,
        indexed: value.indexed,
        stream: value.stream,
        cold_bps: value.cold_bps,
        hot_bytes: value.hot_bytes,
        cold_bytes: value.cold_bytes,
        share_bytes: value.share_bytes,
        stored: value.stored,
        space: value.space,
        rotating_space: value.rotating_space,
        map_bytes: value.map_bytes,
        lookups: value.lookups,
        misses: value.misses,
        point_cold: value.point_cold,
        point_cached: value.point_cached,
        range: value.range,
        scan: value.scan,
        ranked: value.ranked,
        archive: value.archive,
        audit: value.audit,
        hot_repair: value.hot_repair,
        cold_repair: value.cold_repair,
        repair: value.repair,
        rewrite: value.rewrite,
        abandoned: value.abandoned,
        rotate_read: value.rotate_read,
        rotate_write: value.rotate_write,
    }
}

fn fit(plan: &Plan, s: Scenario, d: Design, c: &model::CardVal, index: usize, point: u128) -> Fit {
    let meter = model::Meter {
        plan,
        s,
        d,
        card: c,
    };
    let probe = model::Probe { index, point };
    let covered = model::coverage(d, index);
    let cost = model::query_cost(d, c, index);
    let outcome = meter.outcome(probe, model::M, plan.search_qps);
    let scale = meter.min_ppm(probe).expect("finite scale");
    let base = model::bill(plan, s, d, c, model::limits(plan, s, model::M), index == 3);
    Fit {
        covered: u8::try_from(covered).expect("coverage fits"),
        search: (plan.search_qps * cost).div_ceil(model::QUERY_PARTS),
        pool: outcome.pool,
        source: outcome.source,
        failed: outcome.failed,
        min_ppm: scale,
        max_qps: meter.max_qps(probe, &base, &outcome),
    }
}

fn build(plan: &Plan, s: Scenario, d: Design) -> Row {
    let card = model::card(plan, s, d);
    let cap = model::limits(plan, s, model::M);
    let invoice = model::bill(plan, s, d, &card, cap, false);
    Row {
        scenario: s,
        design: d,
        raw_floor: model::raw_floor(plan, s),
        limits: to_limits(cap),
        card: to_card(&card),
        bill: to_bill(invoice),
        cold: std::array::from_fn(|index| fit(plan, s, d, &card, index, card.point_cold)),
        cached: std::array::from_fn(|index| fit(plan, s, d, &card, index, card.point_cached)),
    }
}

fn issues_of(plan: &Plan, row: &Row, s: Scenario, d: Design) -> Issues {
    let mut issues = Issues::default();
    let mut tally = Tally::default();
    audit::check_row(plan, row, (s, d), "test", &mut issues, &mut tally);
    issues
}

fn has(issues: &Issues, needle: &str) -> bool {
    issues.shown.iter().any(|message| message.contains(needle))
}

#[test]
fn clean_row_matches_the_ledger() {
    let plan = plan();
    let (s, d) = case();
    let row = build(&plan, s, d);
    let mut issues = Issues::default();
    let mut tally = Tally::default();
    audit::check_row(&plan, &row, (s, d), "test", &mut issues, &mut tally);
    assert_eq!(issues.total, 0, "{:?}", issues.shown);
    assert_eq!(tally.rows, 1);
    assert_eq!(tally.cards, 1);
    assert_eq!(tally.bills, 1);
    assert_eq!(tally.limits, 1);
    assert_eq!(tally.fits, 10, "cold and cached, five classes each");
    assert_eq!(tally.ppm, 10);
    assert_eq!(tally.qps, 10);
}

#[test]
fn detects_tampered_charges_and_floors() {
    let plan = plan();
    let (s, d) = case();
    let mut row = build(&plan, s, d);
    row.card.stream += 1;
    assert!(has(&issues_of(&plan, &row, s, d), "card.stream"));
    let mut row = build(&plan, s, d);
    row.card.range += 1;
    assert!(has(&issues_of(&plan, &row, s, d), "card.range"));
    let mut row = build(&plan, s, d);
    row.bill.pool += 1;
    assert!(has(&issues_of(&plan, &row, s, d), "bill.pool"));
    let mut row = build(&plan, s, d);
    row.bill.donors += 1;
    assert!(has(&issues_of(&plan, &row, s, d), "bill.donors"));
    let mut row = build(&plan, s, d);
    row.limits.slow += 1;
    assert!(has(&issues_of(&plan, &row, s, d), "limits.slow"));
    let mut row = build(&plan, s, d);
    row.raw_floor += 1;
    assert!(has(&issues_of(&plan, &row, s, d), "raw_floor"));
}

#[test]
fn detects_tampered_fit_evidence() {
    let plan = plan();
    let (s, d) = case();
    let mut row = build(&plan, s, d);
    row.cold[2].min_ppm += 1;
    assert!(has(&issues_of(&plan, &row, s, d), "min_ppm"));
    let mut row = build(&plan, s, d);
    row.cached[0].min_ppm = row.cached[0].min_ppm.saturating_sub(1).max(1);
    assert!(has(&issues_of(&plan, &row, s, d), "min_ppm"));
    let mut row = build(&plan, s, d);
    row.cold[0].max_qps = Some(row.cold[0].max_qps.unwrap_or(0) + 1);
    assert!(has(&issues_of(&plan, &row, s, d), "max_qps"));
    let mut row = build(&plan, s, d);
    row.cached[1].max_qps = row.cached[1].max_qps.map_or(Some(0), |_| None);
    assert!(has(&issues_of(&plan, &row, s, d), "max_qps"));
    let mut row = build(&plan, s, d);
    row.cold[3].failed ^= 1;
    assert!(has(&issues_of(&plan, &row, s, d), "failed"));
    let mut row = build(&plan, s, d);
    row.cached[4].search += 1;
    assert!(has(&issues_of(&plan, &row, s, d), "search"));
    let mut row = build(&plan, s, d);
    row.cold[0].covered = row.cold[0].covered.wrapping_add(1);
    assert!(has(&issues_of(&plan, &row, s, d), "covered"));
}

#[test]
fn detects_missing_duplicate_and_unexpected_rows() {
    let plan = plan();
    let (s, d) = case();
    let row = build(&plan, s, d);
    let mut expected = BTreeMap::new();
    expected.insert(grid::key(s, d), (s, d));
    let line = serde_json::to_string(&row).expect("row");
    let clean = audit::verify(&plan, &format!("{line}\n"), &expected);
    assert_eq!(clean.issues.total, 0, "{:?}", clean.issues.shown);
    assert_eq!(clean.rows, 1);
    let missing = audit::verify(&plan, "", &expected);
    assert!(has(&missing.issues, "missing"));
    let duplicate = audit::verify(&plan, &format!("{line}\n{line}\n"), &expected);
    assert!(has(&duplicate.issues, "duplicate"));
    let other = Scenario { small: 1000, ..s };
    let unexpected = build(&plan, other, d);
    let text = serde_json::to_string(&unexpected).expect("row");
    assert!(has(
        &audit::verify(&plan, &format!("{text}\n"), &expected).issues,
        "unexpected"
    ));
}

#[test]
fn detects_tampered_jsonl_value() {
    let plan = plan();
    let (s, d) = case();
    let row = build(&plan, s, d);
    let mut expected = BTreeMap::new();
    expected.insert(grid::key(s, d), (s, d));
    let line = serde_json::to_string(&row).expect("row");
    let needle = format!("\"stream\":{},", row.card.stream);
    let tampered = line.replacen(&needle, &format!("\"stream\":{},", row.card.stream + 1), 1);
    assert_ne!(tampered, line);
    let check = audit::verify(&plan, &format!("{tampered}\n"), &expected);
    assert!(
        has(&check.issues, "card.stream"),
        "{:?}",
        check.issues.shown
    );
}

#[test]
fn missing_max_qps_field_is_optional() {
    let plan = plan();
    let (s, d) = case();
    let row = build(&plan, s, d);
    let mut expected = BTreeMap::new();
    expected.insert(grid::key(s, d), (s, d));
    let line = serde_json::to_string(&row).expect("row");
    let mut value: Value = serde_json::from_str(&line).expect("row");
    let mut removed = false;
    for side in ["cold", "cached"] {
        if let Some(fits) = value.get_mut(side).and_then(Value::as_array_mut) {
            for fit in fits {
                if let Some(object) = fit.as_object_mut() {
                    removed |= object.remove("max_qps").is_some();
                }
            }
        }
    }
    assert!(removed);
    let text = serde_json::to_string(&value).expect("row");
    let check = audit::verify(&plan, &format!("{text}\n"), &expected);
    assert_eq!(check.rows, 1);
    assert!(
        !has(&check.issues, "unreadable"),
        "{:?}",
        check.issues.shown
    );
}

#[test]
fn coverage_follows_the_frozen_classes() {
    for d in grid::designs() {
        let k = u128::from(d.indexed);
        let known = if d.indexed == 0 { 0 } else { 48 + k };
        assert_eq!(model::coverage(d, 0), 7 * k);
        assert_eq!(model::coverage(d, 1), known);
        assert_eq!(model::coverage(d, 3), known);
        assert_eq!(model::coverage(d, 2), if d.indexed == 8 { 56 } else { k });
        assert_eq!(
            model::coverage(d, 4),
            if d.terms == Terms::Borrow { 0 } else { known }
        );
    }
}

#[test]
fn guarded_and_cold_charges_follow_the_ledger() {
    for bytes in [1u128, 4096, 724_992, 10_000_000] {
        assert_eq!(model::guarded(bytes), (bytes * 4160).div_ceil(4096));
        assert_eq!(
            model::cold(bytes),
            ((bytes + (bytes * 16).div_ceil(4096)) * 4160).div_ceil(4096)
        );
    }
}

#[test]
fn every_grid_fit_has_an_exact_scale_and_rate_bound() {
    let plan = plan();
    let mut checked = 0u64;
    for s in grid::scenarios(&plan) {
        for d in grid::designs() {
            let c = model::card(&plan, s, d);
            for (index, point) in [
                (0, c.point_cold),
                (1, c.point_cold),
                (2, c.point_cold),
                (3, c.point_cold),
                (4, c.point_cold),
                (0, c.point_cached),
            ] {
                let meter = model::Meter {
                    plan: &plan,
                    s,
                    d,
                    card: &c,
                };
                let probe = model::Probe { index, point };
                let scale = meter.min_ppm(probe).expect("finite scale");
                let at = meter.outcome(probe, scale, plan.search_qps);
                assert_eq!(at.failed, 0, "{s:?} {d:?} class {index} scale {scale}");
                let below = meter.outcome(probe, scale - 1, plan.search_qps);
                assert_ne!(below.failed, 0, "scale {scale} is not minimal");
                let nominal = model::bill(
                    &plan,
                    s,
                    d,
                    &c,
                    model::limits(&plan, s, model::M),
                    index == 3,
                );
                let outcome = meter.outcome(probe, model::M, plan.search_qps);
                match meter.max_qps(probe, &nominal, &outcome) {
                    Some(qps) => {
                        let fits = meter.outcome(probe, model::M, qps).failed;
                        assert_eq!(fits, 0, "max_qps {qps} does not fit");
                        let next = meter.outcome(probe, model::M, qps + 1);
                        assert_ne!(next.failed, 0, "rate {} also fits", qps + 1);
                        assert_ne!(next.failed & 3, 0, "adjacent failure is not a rate cap");
                    }
                    None => {
                        let zero = meter.outcome(probe, model::M, 0).failed;
                        assert_ne!(zero, 0, "zero search rate fits without a bound");
                    }
                }
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 18 * 49 * 6);
}

#[test]
fn plan_derived_grid_is_the_full_product() {
    let plan = plan();
    let expected = grid::expected(&plan);
    assert_eq!(expected.len(), 3 * 3 * 2 * 49);
}
