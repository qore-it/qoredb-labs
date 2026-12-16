//! Shared proof evidence must agree with its own checks and the v18 plan.
use super::*;
use crate::check_store::report::Report;

#[test]
fn v19_appends_shared_proof_checks_that_need_their_own_evidence() {
    let mut report = with_pool();
    report.tier_code = Some(crate::check_store::tier_code::fixture());
    report.packing = Some(crate::check_store::packing::fixture());
    report.packing_plan = Some(crate::check_store::packing_plan::fixture());
    report.proofs = Some(crate::check_store::proofs::fixture());
    for check in &mut report.checks {
        if check.id.starts_with("tier.code_")
            || check.id.starts_with("packing.")
            || check.id.starts_with("proof.")
        {
            if check.status != "pass" {
                report.counts.unchecked -= 1;
                report.counts.passed += 1;
            }
            check.status = "pass";
        }
    }
    let parse = |r: &Report| Baseline::parse(&serde_json::to_vec(r).unwrap(), &r.plan.sha256);
    parse(&report).unwrap();
    report
        .proofs
        .as_mut()
        .unwrap()
        .dependent_shared
        .catalog_lookups = 2;
    assert!(parse(&report).is_err());
    report.proofs = Some(crate::check_store::proofs::fixture());
    report.proofs.as_mut().unwrap().repeated.reuses = 0;
    assert!(parse(&report).is_err());
    report.proofs = Some(crate::check_store::proofs::fixture());
    report.proofs.as_mut().unwrap().fresh.store_id = [4; 16];
    assert!(parse(&report).is_err());
    report.proofs = None;
    assert!(parse(&report).is_err());
    report.proofs = Some(crate::check_store::proofs::fixture());
    report.packing_plan = None;
    assert!(parse(&report).is_err());
    report.packing_plan = Some(crate::check_store::packing_plan::fixture());
    parse(&report).unwrap();
}
