use super::*;
use serde_json::json;

mod inventory;
mod placement;
mod proofs;
mod scrub;
mod window;

fn report() -> super::super::report::Report {
    let artifact = Artifact {
        path: "test".into(),
        sha256: "1".repeat(64),
        bytes: 1,
    };
    let mut run = Session::new(artifact.clone(), artifact, "generated".into(), false);
    run.record("init", "store", true, "".into());
    run.fail("ingest.prefix", "store", "error".into());
    close(&mut run);
    run.finish()
}

#[test]
fn never_turn_unchecked_into_fixed_or_passed() {
    let mut report = report();
    assert_eq!(report.counts.unchecked, checks().count() as u64 - 2);
    let plan = &report.plan.sha256;
    let previous = Baseline::parse(&serde_json::to_vec(&report).unwrap(), plan).unwrap();
    report.checks[0].status = "fail";
    report.checks[1].status = "pass";
    report.checks[2].status = "pass";
    let delta = previous.compare(&report.checks);
    assert_eq!(delta.fixed, ["ingest.prefix"]);
    assert_eq!(delta.newly_verified, ["pin.cut"]);
    assert_eq!(delta.regressed, ["init"]);
}

fn complete(
    partition: Option<super::super::partition::Observation>,
    tier: Option<super::super::tier::Observation>,
) -> super::super::report::Report {
    let artifact = Artifact {
        path: "test".into(),
        sha256: "1".repeat(64),
        bytes: 1,
    };
    let mut run = Session::new(artifact.clone(), artifact, "generated".into(), false);
    for id in checks() {
        if matches!(
            id,
            "ingest.grouped"
                | "audit.auto_recovery"
                | "tier.frame_damage"
                | "tier.cache_damage"
                | "tier.mirror_audit"
                | "tier.pool_admission"
                | "tier.pool_placement"
                | "tier.pool_loss"
                | "tier.pool_charges"
                | "tier.pool_recovery"
                | "tier.pool_audit"
                | "tier.pool_balanced"
                | "tier.pool_donor_second"
                | "compact.admission"
                | "compact.control"
                | "compact.conversion"
                | "compact.accounting"
                | "compact.replay"
                | "compact.recovery"
                | "compact.audit"
                | "tier.code_admission"
                | "tier.code_seed"
                | "tier.code_health"
                | "tier.code_pairs"
                | "tier.code_failover"
                | "tier.code_exhaustion"
                | "tier.code_repair"
                | "tier.code_backup"
                | "tier.code_audit"
                | "packing.admission"
                | "packing.control"
                | "packing.independent"
                | "packing.temporal"
                | "packing.winners"
                | "packing.answers"
                | "packing.retry"
                | "packing.recovery"
                | "packing.audit"
                | "packing.plan_modes"
                | "packing.plan_control"
                | "packing.plan_first"
                | "packing.planned"
                | "packing.adaptive"
                | "packing.plan_cold"
                | "packing.plan_recovery"
                | "packing.plan_audit"
                | "proof.admission"
                | "proof.identity"
                | "proof.independent"
                | "proof.dependent"
                | "proof.adaptive"
                | "proof.control"
                | "proof.repeated"
                | "proof.rebind"
                | "proof.damage"
                | "proof.audit"
                | "placement.admission"
                | "placement.control"
                | "placement.cycle"
                | "placement.balanced"
                | "placement.names"
                | "placement.marker"
                | "placement.degrade"
                | "placement.partial"
                | "placement.growth"
                | "placement.audit"
                | "window.admission"
                | "window.online"
                | "window.window"
                | "window.masks"
                | "window.names"
                | "window.legacy"
                | "window.restart"
                | "window.continue"
                | "window.degrade"
                | "window.recover"
                | "window.audit"
                | "scrub.admission"
                | "scrub.healthy"
                | "scrub.repair"
                | "scrub.degraded"
                | "scrub.waiting"
                | "scrub.return"
                | "scrub.reset"
                | "scrub.audit"
        ) {
            run.unchecked(id, "test", "not run".into());
        } else {
            run.record(id, "test", true, "".into());
        }
    }
    run.partition = partition;
    run.tier = tier;
    close(&mut run);
    run.finish()
}

#[test]
fn early_partition_failure_remains_comparable_before_any_audit_evidence() {
    let mut failed = complete(None, Some(super::super::tier::fixture()));
    let mut tail = false;
    for check in &mut failed.checks {
        if check.id == "partition.answers" {
            tail = true;
            check.status = "fail";
            failed.counts.passed -= 1;
            failed.counts.failed += 1;
        } else if tail && check.status == "pass" {
            check.status = "unchecked";
            failed.counts.passed -= 1;
            failed.counts.unchecked += 1;
        }
    }
    failed.tier = None;
    failed.tier_mirror = None;
    Baseline::parse(&serde_json::to_vec(&failed).unwrap(), &failed.plan.sha256).unwrap();
    failed.partition = Some(super::super::partition::fixture());
    assert!(Baseline::parse(&serde_json::to_vec(&failed).unwrap(), &failed.plan.sha256).is_err());
}

#[test]
fn partition_evidence_must_match_its_check() {
    let tier = Some(super::super::tier::fixture());
    let good = complete(Some(super::super::partition::fixture()), tier);
    Baseline::parse(&serde_json::to_vec(&good).unwrap(), &good.plan.sha256).unwrap();
    let mut forged = complete(Some(super::super::partition::fixture()), tier);
    forged.partition.as_mut().unwrap().directory_bytes = 0;
    assert!(Baseline::parse(&serde_json::to_vec(&forged).unwrap(), &forged.plan.sha256).is_err());
    let missing = complete(None, tier);
    assert!(Baseline::parse(&serde_json::to_vec(&missing).unwrap(), &missing.plan.sha256).is_err());
}

#[test]
fn tier_evidence_must_match_its_check() {
    let partition = Some(super::super::partition::fixture());
    let good = complete(partition, Some(super::super::tier::fixture()));
    Baseline::parse(&serde_json::to_vec(&good).unwrap(), &good.plan.sha256).unwrap();
    let mut forged = complete(partition, Some(super::super::tier::fixture()));
    forged.tier.as_mut().unwrap().parked_locator_bytes = 0;
    assert!(Baseline::parse(&serde_json::to_vec(&forged).unwrap(), &forged.plan.sha256).is_err());
    let missing = complete(partition, None);
    assert!(Baseline::parse(&serde_json::to_vec(&missing).unwrap(), &missing.plan.sha256).is_err());
}

fn with_proofs(cache: bool) -> super::super::report::Report {
    let mut report = complete(
        Some(super::super::partition::fixture()),
        Some(super::super::tier::fixture()),
    );
    for check in &mut report.checks {
        if check.id == "tier.frame_damage" || (cache && check.id == "tier.cache_damage") {
            check.status = "pass";
            report.counts.passed += 1;
            report.counts.unchecked -= 1;
        }
    }
    report.tier_read = Some(super::super::tier_read::fixture());
    report.tier_cache = cache.then(super::super::tier_cache::fixture);
    report
}

#[test]
fn frame_read_evidence_must_match_its_own_check() {
    let mut r = with_proofs(false);
    let parse = |r: &super::super::report::Report| {
        Baseline::parse(&serde_json::to_vec(r).unwrap(), &r.plan.sha256)
    };
    parse(&r).unwrap();
    r.tier_read.as_mut().unwrap().covered_whole_reads = 1;
    assert!(parse(&r).is_err());
    r.tier_read = None;
    assert!(parse(&r).is_err());
}

#[test]
fn transient_cache_evidence_must_match_its_own_check() {
    let mut r = with_proofs(true);
    let parse = |r: &super::super::report::Report| {
        Baseline::parse(&serde_json::to_vec(r).unwrap(), &r.plan.sha256)
    };
    parse(&r).unwrap();
    let o = r.tier_cache.as_mut().unwrap();
    o.cold_whole_bytes += 1;
    o.saved_bytes += 2;
    assert!(parse(&r).is_err());
    r.tier_cache = Some(super::super::tier_cache::fixture());
    r.tier_cache.as_mut().unwrap().resident_bytes = 225;
    assert!(parse(&r).is_err());
    r.tier_cache = None;
    assert!(parse(&r).is_err());
}

#[test]
fn mirror_evidence_must_match_its_own_check() {
    let mut r = with_proofs(true);
    r.checks
        .iter_mut()
        .find(|c| c.id == "tier.mirror_audit")
        .unwrap()
        .status = "pass";
    r.counts.passed += 1;
    r.counts.unchecked -= 1;
    r.tier_mirror = Some(super::super::tier_mirror::fixture());
    let parse = |r: &super::super::report::Report| {
        Baseline::parse(&serde_json::to_vec(r).unwrap(), &r.plan.sha256)
    };
    parse(&r).unwrap();
    let o = r.tier_mirror.as_mut().unwrap();
    o.first_range_bytes += 1;
    o.partial_bytes += 1;
    o.partial_written_bytes += 1;
    o.partial_primary_read_bytes += o.partial_checked_ranges;
    o.partial_mirror_read_bytes += o.partial_checked_ranges;
    o.protect_first_written_bytes += 1;
    o.protect_first_read_bytes += 2;
    o.protect_written_bytes -= 1;
    super::super::tier_mirror::validate(true, r.tier_mirror).unwrap();
    assert!(parse(&r).is_err());
    r.tier_mirror = Some(super::super::tier_mirror::fixture());
    r.tier_mirror.as_mut().unwrap().protect_written_bytes += 1;
    assert!(parse(&r).is_err());
    r.tier_mirror = None;
    assert!(parse(&r).is_err());
}

#[test]
fn an_earlier_mirror_failure_remains_recordable_without_evidence() {
    let mut failed = complete(
        Some(super::super::partition::fixture()),
        Some(super::super::tier::fixture()),
    );
    failed.tier_mirror = None;
    let mut tail = false;
    for check in &mut failed.checks {
        if check.id == "tier.mirror_repair" {
            tail = true;
            check.status = "fail";
            failed.counts.passed -= 1;
            failed.counts.failed += 1;
        } else if tail && check.status == "pass" {
            check.status = "unchecked";
            failed.counts.passed -= 1;
            failed.counts.unchecked += 1;
        }
    }
    assert!(failed.tier_mirror.is_none());
    Baseline::parse(&serde_json::to_vec(&failed).unwrap(), &failed.plan.sha256).unwrap();
}

#[test]
fn an_earlier_cache_failure_remains_recordable_without_evidence() {
    let partition = Some(super::super::partition::fixture());
    let tier = Some(super::super::tier::fixture());
    let mut failed = complete(partition, tier);
    for check in &mut failed.checks {
        if check.id == "tier.cache_miss_hit" {
            check.status = "fail";
            failed.counts.passed -= 1;
            failed.counts.failed += 1;
        }
    }
    assert!(failed.tier_cache.is_none());
    Baseline::parse(&serde_json::to_vec(&failed).unwrap(), &failed.plan.sha256).unwrap();
}

fn with_pool() -> super::super::report::Report {
    let mut report = with_proofs(true);
    for check in &mut report.checks {
        if check.id.starts_with("tier.pool_") || check.id == "tier.mirror_audit" {
            check.status = "pass";
            report.counts.passed += 1;
            report.counts.unchecked -= 1;
        }
    }
    report.tier_mirror = Some(super::super::tier_mirror::fixture());
    report.tier_pool = Some(super::super::tier_pool::fixture());
    report.tier_donors = Some(super::super::donors::fixture());
    report
}

#[test]
fn pool_evidence_must_match_its_own_check_and_tie_its_bytes() {
    let mut r = with_pool();
    let parse = |r: &super::super::report::Report| {
        Baseline::parse(&serde_json::to_vec(r).unwrap(), &r.plan.sha256)
    };
    parse(&r).unwrap();
    let o = r.tier_pool.as_mut().unwrap();
    o.read_verified = 2;
    assert!(parse(&r).is_err());
    r.tier_pool = Some(super::super::tier_pool::fixture());
    let o = r.tier_pool.as_mut().unwrap();
    o.external_bytes -= 1;
    o.range_bytes[3] -= 1;
    o.recover_source_bytes -= 1;
    o.recover_read_bytes -= 6;
    o.pool_written_bytes -= 3;
    o.pool_readback_bytes -= 3;
    o.recover_selected_bytes -= 1;
    super::super::tier_pool::validate(true, r.tier_pool).unwrap();
    assert!(parse(&r).is_err());
    r.tier_pool = None;
    assert!(parse(&r).is_err());
    let mut early = with_pool();
    let mut tail = false;
    for check in &mut early.checks {
        if check.id == "tier.pool_placement" {
            tail = true;
            check.status = "fail";
            early.counts.passed -= 1;
            early.counts.failed += 1;
        } else if tail && check.status == "pass" {
            check.status = "unchecked";
            early.counts.passed -= 1;
            early.counts.unchecked += 1;
        }
    }
    early.tier_pool = None;
    early.tier_donors = None;
    assert!(Baseline::parse(&serde_json::to_vec(&early).unwrap(), &early.plan.sha256).is_ok());
}

#[test]
fn v15_appends_the_compact_and_donor_checks() {
    let ids = inventory(COMPACT_SCHEMA).unwrap();
    let mut expected = checks().skip(142).collect::<Vec<_>>();
    expected.truncate(9);
    assert_eq!(&ids[142..], expected.as_slice());
    assert_eq!(
        expected,
        crate::check_store::runner::service::DONOR_CHECKS
            .iter()
            .chain(crate::check_store::runner::service::COMPACT_CHECKS.iter())
            .copied()
            .collect::<Vec<_>>()
    );
}

#[test]
fn v16_appends_the_coded_checks_and_v17_v18_the_packing_ones() {
    let ids = inventory(REPORT_SCHEMA).unwrap();
    let v15 = inventory(COMPACT_SCHEMA).unwrap();
    let v16 = inventory(CODE_SCHEMA).unwrap();
    let v18 = inventory(PACKING_PLAN_SCHEMA).unwrap();
    let v19 = inventory(PROOFS_SCHEMA).unwrap();
    assert_eq!(&ids[..151], v15.as_slice());
    assert_eq!(&ids[..160], v16.as_slice());
    assert_eq!(&ids[..v18.len()], v18.as_slice());
    assert_eq!(
        &ids[151..160],
        crate::check_store::runner::service::CODE_CHECKS,
        "the coded inventory is not appended after v15"
    );
    assert_eq!(
        &ids[160..169],
        crate::check_store::runner::service::PACKING_CHECKS,
        "the packing inventory is not appended after v16"
    );
    assert_eq!(
        &ids[169..v18.len()],
        crate::check_store::runner::service::PACKING_PLAN_CHECKS,
        "the plan inventory is not appended after v17"
    );
    assert_eq!(
        &ids[v18.len()..v19.len()],
        crate::check_store::runner::service::PROOF_CHECKS,
        "the shared proof inventory is not appended after v18"
    );
    assert_eq!(
        &ids[v19.len()..inventory(PLACEMENT_SCHEMA).unwrap().len()],
        crate::check_store::runner::service::PLACEMENT_CHECKS,
        "the coded placement inventory is not appended after v19"
    );
    assert_eq!(
        &ids[inventory(PLACEMENT_SCHEMA).unwrap().len()..inventory(WINDOW_SCHEMA).unwrap().len()],
        crate::check_store::runner::service::WINDOW_CHECKS,
        "the code window inventory is not appended after v20"
    );
    assert_eq!(
        &ids[inventory(WINDOW_SCHEMA).unwrap().len()..],
        crate::check_store::runner::service::SCRUB_CHECKS,
        "the coded scrub inventory is not appended after v21"
    );
    let mut current = with_pool();
    current.tier_code = Some(super::super::tier_code::fixture());
    current.packing = Some(super::super::packing::fixture());
    current.packing_plan = Some(super::super::packing_plan::fixture());
    for check in &mut current.checks {
        if check.id.starts_with("tier.code_") || check.id.starts_with("packing.") {
            if check.status != "pass" {
                current.counts.unchecked -= 1;
                current.counts.passed += 1;
            }
            check.status = "pass";
        }
    }
    Baseline::parse(&serde_json::to_vec(&current).unwrap(), &current.plan.sha256).unwrap();
    current.tier_code.as_mut().unwrap().repair_created += 1;
    assert!(Baseline::parse(&serde_json::to_vec(&current).unwrap(), &current.plan.sha256).is_err());
    current.tier_code = None;
    assert!(Baseline::parse(&serde_json::to_vec(&current).unwrap(), &current.plan.sha256).is_err());
    current.tier_code = Some(super::super::tier_code::fixture());
    current.packing.as_mut().unwrap().anchor_stored += 1;
    assert!(Baseline::parse(&serde_json::to_vec(&current).unwrap(), &current.plan.sha256).is_err());
    current.packing = None;
    assert!(Baseline::parse(&serde_json::to_vec(&current).unwrap(), &current.plan.sha256).is_err());
    current.packing = Some(super::super::packing::fixture());
    current.packing_plan.as_mut().unwrap().first_gain += 1;
    assert!(Baseline::parse(&serde_json::to_vec(&current).unwrap(), &current.plan.sha256).is_err());
    current.packing_plan = None;
    assert!(Baseline::parse(&serde_json::to_vec(&current).unwrap(), &current.plan.sha256).is_err());
}

#[test]
fn a_v13_report_loses_no_coverage_but_the_pool_checks_are_added() {
    let current = report();
    let mut old = serde_json::to_value(&current).unwrap();
    old["schema"] = json!("qoredb-goals/check-store-report/v13");
    old["checks"]
        .as_array_mut()
        .unwrap()
        .truncate(inventory(TIER_MIRROR_SCHEMA).unwrap().len());
    old["counts"]["total"] = json!(inventory(TIER_MIRROR_SCHEMA).unwrap().len());
    old["counts"]["unchecked"] = json!(inventory(TIER_MIRROR_SCHEMA).unwrap().len() - 2);
    let previous =
        Baseline::parse(&serde_json::to_vec(&old).unwrap(), &current.plan.sha256).unwrap();
    let delta = previous.compare(&current.checks);
    assert_eq!(
        delta.added,
        checks()
            .skip(inventory(TIER_MIRROR_SCHEMA).unwrap().len())
            .collect::<Vec<_>>()
    );
    assert!(delta.lost_coverage.is_empty() && delta.regressed.is_empty() && delta.fixed.is_empty());
}

#[test]
fn reject_changed_plan_forged_counts_or_repeated_checks() {
    let mut record = serde_json::to_value(report()).unwrap();
    let rejected = |r: &serde_json::Value, plan: &str| {
        Baseline::parse(&serde_json::to_vec(r).unwrap(), plan).is_err()
    };
    assert!(rejected(&record, "different"));
    let plan = "1".repeat(64);
    record["counts"]["passed"] = json!(20);
    assert!(rejected(&record, &plan));
    record["counts"]["passed"] = json!(1);
    record["checks"][0]["id"] = json!("ingest.prefix");
    assert!(rejected(&record, &plan));
}
