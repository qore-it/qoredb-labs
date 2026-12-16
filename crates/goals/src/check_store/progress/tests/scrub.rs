//! Coded scrub evidence must agree with its own checks, its own charges and
//! the shared v20 subject.
use super::*;
use crate::check_store::report::Report;

fn with_scrub() -> Report {
    let mut report = with_pool();
    report.placement = Some(crate::check_store::placement::fixture());
    report.window = Some(crate::check_store::window::fixture());
    report.scrub = Some(crate::check_store::scrub::fixture());
    for check in &mut report.checks {
        let scrub = check.id.starts_with("scrub.")
            || check.id.starts_with("window.")
            || check.id.starts_with("placement.");
        if scrub && check.status != "pass" {
            report.counts.unchecked -= 1;
            report.counts.passed += 1;
            check.status = "pass";
        }
    }
    report
}

#[test]
fn v22_appends_the_scrub_checks_that_need_their_own_evidence() {
    let mut report = with_scrub();
    let parse = |r: &Report| Baseline::parse(&serde_json::to_vec(r).unwrap(), &r.plan.sha256);
    parse(&report).unwrap();
    assert_eq!(report.counts.total, checks().count() as u64);
    let scrub = report.scrub.as_ref().unwrap();
    assert_eq!(scrub.held.work.scanned_ranges, 16);
    report.scrub.as_mut().unwrap().held.passes = 1;
    assert!(parse(&report).is_err());
    report.scrub = Some(crate::check_store::scrub::fixture());
    report.scrub.as_mut().unwrap().healthy.work.members[3].read_bytes += 1;
    assert!(parse(&report).is_err());
    report.scrub = Some(crate::check_store::scrub::fixture());
    report.scrub.as_mut().unwrap().route_bytes -= 1;
    assert!(parse(&report).is_err());
    report.scrub = Some(crate::check_store::scrub::fixture());
    report.scrub.as_mut().unwrap().objects[7].length += 1;
    assert!(parse(&report).is_err());
    report.scrub = None;
    assert!(parse(&report).is_err());
    report.scrub = Some(crate::check_store::scrub::fixture());
    report.checks.iter_mut().for_each(|check| {
        if check.id == "scrub.return" {
            check.status = "unchecked";
        }
    });
    assert!(parse(&report).is_err());
    report.checks.iter_mut().for_each(|check| {
        if check.id == "scrub.return" {
            check.status = "pass";
        }
    });
    parse(&report).unwrap();
}

#[test]
fn a_v21_report_still_compares_against_the_shorter_inventory() {
    let current = report();
    let mut old = serde_json::to_value(&current).unwrap();
    old["schema"] = json!(WINDOW_SCHEMA);
    let keep = inventory(WINDOW_SCHEMA).unwrap().len();
    old["checks"].as_array_mut().unwrap().truncate(keep);
    old["counts"]["total"] = json!(keep);
    old["counts"]["unchecked"] = json!(keep - 2);
    let previous =
        Baseline::parse(&serde_json::to_vec(&old).unwrap(), &current.plan.sha256).unwrap();
    let delta = previous.compare(&current.checks);
    let scrub = inventory(SCRUB_SCHEMA).unwrap().len() - keep;
    let extent = inventory(EXTENT_SCHEMA).unwrap().len() - keep;
    assert_eq!(delta.added, checks().skip(keep).collect::<Vec<_>>());
    assert!(
        delta.added[..scrub]
            .iter()
            .all(|id| id.starts_with("scrub."))
    );
    assert!(
        delta.added[scrub..extent]
            .iter()
            .all(|id| id.starts_with("extent.") || id.starts_with("worker."))
    );
    assert!(delta.lost_coverage.is_empty() && delta.fixed.is_empty());
    let previous = inventory(SCRUB_SCHEMA).unwrap();
    old["schema"] = json!(SCRUB_SCHEMA);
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
        .expect("a v22 report still compares");
}

#[test]
fn the_scrub_and_placement_evidence_must_share_one_subject() {
    let placed = crate::check_store::placement::fixture();
    let scrub = crate::check_store::scrub::fixture();
    assert!(validate_scrubs(|_| true, Some(placed.clone()), Some(scrub.clone())).is_ok());
    assert!(validate_scrubs(|_| true, None, Some(scrub.clone())).is_err());
    let mut other_store = placed.clone();
    other_store.control.store_id = [4; 16];
    assert!(validate_scrubs(|_| true, Some(other_store), Some(scrub.clone())).is_err());
    let mut other_objects = placed;
    other_objects.objects[5].length += 1;
    assert!(validate_scrubs(|_| true, Some(other_objects), Some(scrub.clone())).is_err());
    assert!(
        validate_scrubs(
            |id| id != "scrub.audit",
            Some(crate::check_store::placement::fixture()),
            None
        )
        .is_ok()
    );
    assert!(
        validate_scrubs(
            |_| true,
            Some(crate::check_store::placement::fixture()),
            None
        )
        .is_err()
    );
    let mut report = with_scrub();
    report.scrub.as_mut().unwrap().objects[5].length += 1;
    let parse = |r: &Report| Baseline::parse(&serde_json::to_vec(r).unwrap(), &r.plan.sha256);
    assert!(parse(&report).is_err());
}
