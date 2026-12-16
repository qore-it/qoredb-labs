//! Grouped extent evidence must agree with its own checks, its own derived
//! charges and the shared v20 subject.
use super::*;
use crate::check_store::report::Report;

fn with_extents() -> Report {
    let mut report = with_pool();
    report.placement = Some(crate::check_store::placement::fixture());
    report.window = Some(crate::check_store::window::fixture());
    report.scrub = Some(crate::check_store::scrub::fixture());
    report.extent = Some(crate::check_store::extent::fixture());
    for check in &mut report.checks {
        let coded = check.id.starts_with("scrub.")
            || check.id.starts_with("window.")
            || check.id.starts_with("placement.")
            || check.id.starts_with("extent.")
            || check.id.starts_with("worker.");
        if coded && check.status != "pass" {
            report.counts.unchecked -= 1;
            report.counts.passed += 1;
            check.status = "pass";
        }
    }
    report
}

#[test]
fn v23_appends_the_grouped_extent_checks_with_their_own_evidence() {
    let mut report = with_extents();
    let parse = |r: &Report| Baseline::parse(&serde_json::to_vec(r).unwrap(), &r.plan.sha256);
    parse(&report).unwrap();
    assert_eq!(report.counts.total, checks().count() as u64);
    assert_eq!(report.counts.total, 226);
    let extent = report.extent.as_ref().unwrap();
    assert_eq!(extent.counts, [5, 5, 5, 1]);
    assert_eq!(extent.healthy.passes, 2);
    report.extent.as_mut().unwrap().healthy.passes = 3;
    assert!(parse(&report).is_err());
    report.extent = Some(crate::check_store::extent::fixture());
    report.extent.as_mut().unwrap().layout_workers.transfers = 16;
    assert!(parse(&report).is_err());
    report.extent = Some(crate::check_store::extent::fixture());
    report.extent.as_mut().unwrap().complete.return_work.members[2].read_bytes += 1;
    assert!(parse(&report).is_err());
    report.extent = Some(crate::check_store::extent::fixture());
    report.extent.as_mut().unwrap().objects[3].length += 1;
    assert!(parse(&report).is_err());
    report.extent = None;
    assert!(parse(&report).is_err());
    report.extent = Some(crate::check_store::extent::fixture());
    report.checks.iter_mut().for_each(|check| {
        if check.id == "extent.restore" {
            check.status = "unchecked";
        }
    });
    assert!(parse(&report).is_err());
    report.checks.iter_mut().for_each(|check| {
        if check.id == "extent.restore" {
            check.status = "pass";
        }
    });
    parse(&report).unwrap();
}

#[test]
fn a_v22_report_still_compares_against_the_shorter_inventory() {
    let current = report();
    let mut old = serde_json::to_value(&current).unwrap();
    old["schema"] = json!(SCRUB_SCHEMA);
    let keep = inventory(SCRUB_SCHEMA).unwrap().len();
    assert_eq!(keep, 217);
    old["checks"].as_array_mut().unwrap().truncate(keep);
    old["counts"]["total"] = json!(keep);
    old["counts"]["unchecked"] = json!(keep - 2);
    let previous =
        Baseline::parse(&serde_json::to_vec(&old).unwrap(), &current.plan.sha256).unwrap();
    let delta = previous.compare(&current.checks);
    assert_eq!(delta.added, checks().skip(keep).collect::<Vec<_>>());
    assert!(
        delta
            .added
            .iter()
            .all(|id| id.starts_with("extent.") || id.starts_with("worker."))
    );
    assert!(delta.lost_coverage.is_empty() && delta.fixed.is_empty());
    old["schema"] = json!(REPORT_SCHEMA);
    assert!(Baseline::parse(&serde_json::to_vec(&old).unwrap(), &current.plan.sha256).is_err());
}

#[test]
fn the_extent_and_scrub_evidence_must_share_one_subject() {
    let placed = crate::check_store::placement::fixture();
    let scrub = crate::check_store::scrub::fixture();
    let extent = crate::check_store::extent::fixture();
    assert!(
        validate_extents(
            |_| true,
            Some(placed.clone()),
            Some(scrub.clone()),
            Some(extent.clone())
        )
        .is_ok()
    );
    assert!(validate_extents(|_| true, Some(placed.clone()), None, Some(extent.clone())).is_err());
    assert!(validate_extents(|_| true, None, Some(scrub.clone()), Some(extent.clone())).is_err());
    let mut other_objects = scrub.clone();
    other_objects.objects[5].length += 1;
    assert!(
        validate_extents(
            |_| true,
            Some(placed.clone()),
            Some(other_objects),
            Some(extent.clone())
        )
        .is_err()
    );
    assert!(
        validate_extents(
            |id| id != "scrub.audit",
            Some(placed.clone()),
            Some(scrub),
            Some(extent)
        )
        .is_err()
    );
    assert!(validate_extents(|id| id != "extent.audit", Some(placed.clone()), None, None).is_ok());
    let mut report = with_extents();
    report.extent.as_mut().unwrap().objects[5].length += 1;
    let parse = |r: &Report| Baseline::parse(&serde_json::to_vec(r).unwrap(), &r.plan.sha256);
    assert!(parse(&report).is_err());
}
