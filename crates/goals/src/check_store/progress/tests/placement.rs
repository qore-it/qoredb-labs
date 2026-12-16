//! Coded placement evidence must agree with its own checks and its objects.
use super::*;
use crate::check_store::report::Report;

/// A complete history whose placement checks and evidence are passing.
fn with_placement() -> Report {
    let mut report = with_pool();
    report.packing = Some(crate::check_store::packing::fixture());
    report.packing_plan = Some(crate::check_store::packing_plan::fixture());
    report.proofs = Some(crate::check_store::proofs::fixture());
    report.placement = Some(crate::check_store::placement::fixture());
    for check in &mut report.checks {
        if matches!(
            check.id.split('.').next(),
            Some("packing" | "proof" | "placement")
        ) && check.status != "pass"
        {
            report.counts.unchecked -= 1;
            report.counts.passed += 1;
            check.status = "pass";
        }
    }
    report
}

#[test]
fn v20_appends_coded_placement_checks_that_need_their_own_evidence() {
    let mut report = with_placement();
    let parse = |r: &Report| Baseline::parse(&serde_json::to_vec(r).unwrap(), &r.plan.sha256);
    parse(&report).unwrap();
    report.placement.as_mut().unwrap().cycle.bucket_bytes[0] += 1;
    assert!(parse(&report).is_err());
    report.placement = Some(crate::check_store::placement::fixture());
    report.placement.as_mut().unwrap().objects[0].length += 1;
    assert!(parse(&report).is_err());
    report.placement = Some(crate::check_store::placement::fixture());
    report.placement.as_mut().unwrap().grown.external_through = 15;
    assert!(parse(&report).is_err());
    report.placement = None;
    assert!(parse(&report).is_err());
    report.placement = Some(crate::check_store::placement::fixture());
    parse(&report).unwrap();
}
