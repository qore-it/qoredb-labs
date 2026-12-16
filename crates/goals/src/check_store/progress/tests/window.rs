//! Code-window evidence must agree with its own checks, its masks and the plan.
use super::*;
use crate::check_store::report::Report;

/// A complete history whose window checks and evidence are passing.
fn with_window() -> Report {
    let mut report = with_pool();
    report.placement = Some(crate::check_store::placement::fixture());
    report.window = Some(crate::check_store::window::fixture());
    for check in &mut report.checks {
        if (check.id.starts_with("window.") || check.id.starts_with("placement."))
            && check.status != "pass"
        {
            report.counts.unchecked -= 1;
            report.counts.passed += 1;
            check.status = "pass";
        }
    }
    report
}

#[test]
fn v21_appends_code_window_checks_that_need_their_own_evidence() {
    let mut report = with_window();
    let parse = |r: &Report| Baseline::parse(&serde_json::to_vec(r).unwrap(), &r.plan.sha256);
    parse(&report).unwrap();
    assert_eq!(report.counts.total, checks().count() as u64);
    assert_eq!(report.window.as_ref().unwrap().answers, 16);
    report.window.as_mut().unwrap().window.visible_ranges -= 1;
    assert!(parse(&report).is_err());
    report.window = Some(crate::check_store::window::fixture());
    report.window.as_mut().unwrap().online_layout.mask_bytes[3] += 1;
    assert!(parse(&report).is_err());
    report.window = Some(crate::check_store::window::fixture());
    report.window.as_mut().unwrap().objects[2].length += 1;
    assert!(parse(&report).is_err());
    report.window = Some(crate::check_store::window::fixture());
    report.window.as_mut().unwrap().degraded.decisions = 16;
    assert!(parse(&report).is_err());
    report.window = None;
    assert!(parse(&report).is_err());
    report.window = Some(crate::check_store::window::fixture());
    report.checks.iter_mut().for_each(|check| {
        if check.id == "window.recover" {
            check.status = "unchecked";
        }
    });
    assert!(parse(&report).is_err());
    report.checks.iter_mut().for_each(|check| {
        if check.id == "window.recover" {
            check.status = "pass";
        }
    });
    parse(&report).unwrap();
}

#[test]
fn a_v20_report_still_compares_against_the_shorter_inventory() {
    let current = report();
    let mut old = serde_json::to_value(&current).unwrap();
    old["schema"] = json!(PLACEMENT_SCHEMA);
    let keep = inventory(PLACEMENT_SCHEMA).unwrap().len();
    old["checks"].as_array_mut().unwrap().truncate(keep);
    old["counts"]["total"] = json!(keep);
    old["counts"]["unchecked"] = json!(keep - 2);
    let previous =
        Baseline::parse(&serde_json::to_vec(&old).unwrap(), &current.plan.sha256).unwrap();
    let delta = previous.compare(&current.checks);
    let window = inventory(WINDOW_SCHEMA).unwrap().len() - keep;
    let scrub = inventory(SCRUB_SCHEMA).unwrap().len() - keep;
    assert_eq!(delta.added, checks().skip(keep).collect::<Vec<_>>());
    assert!(
        delta.added[..window]
            .iter()
            .all(|id| id.starts_with("window."))
    );
    assert!(
        delta.added[window..scrub]
            .iter()
            .all(|id| id.starts_with("scrub."))
    );
    assert!(delta.lost_coverage.is_empty() && delta.fixed.is_empty());
    let previous = inventory(WINDOW_SCHEMA).unwrap();
    old["schema"] = json!(WINDOW_SCHEMA);
    old["checks"] = json!(
        previous
            .iter()
            .map(|id| json!({"id": id, "group": "test", "status": "unchecked", "detail": ""}))
            .collect::<Vec<_>>()
    );
    old["counts"]["total"] = json!(previous.len());
    old["counts"]["passed"] = json!(0);
    old["counts"]["failed"] = json!(0);
    old["counts"]["unchecked"] = json!(previous.len());
    Baseline::parse(&serde_json::to_vec(&old).unwrap(), &current.plan.sha256)
        .expect("a v21 report still compares");
}

#[test]
fn the_window_and_placement_evidence_must_share_one_subject() {
    let placed = crate::check_store::placement::fixture();
    let window = crate::check_store::window::fixture();
    assert!(shared_subject(&placed, &window));
    let mut other_store = placed.clone();
    other_store.control.store_id = [4; 16];
    assert!(!shared_subject(&other_store, &window));
    let mut other_objects = placed;
    other_objects.objects[5].length += 1;
    assert!(!shared_subject(&other_objects, &window));
    let mut report = with_window();
    report.window.as_mut().unwrap().objects[5].length += 1;
    let parse = |r: &Report| Baseline::parse(&serde_json::to_vec(r).unwrap(), &r.plan.sha256);
    assert!(parse(&report).is_err());
}
