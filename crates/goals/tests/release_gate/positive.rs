use std::collections::BTreeSet;

use qoredb_goals::{
    AssessmentOutcome, CheckRule, CheckStatus, ColdState, FLOOR_LOGICAL_RETAINED_BYTES,
    QOREDB_DOMAIN, SourceKind, evaluate, qoredb_gate,
    release::{DEFAULT, PROFILE, SUITES},
};

use crate::fixture::{
    EVENTS, EXPECTED_SUITES, Fixture, HEAD, MAX_AUDIT_MS, MAX_BACKUP_MS, MAX_COLD_OPEN_MS,
    MAX_COMMIT_P99_US, MAX_PEAK_RSS_BYTES, MAX_POINT_P99_US, MAX_RECOVERY_MS, MAX_RESTORE_MS,
    METRIC_SPECS, MIN_DURABLE_PAYLOAD_BPS, MIN_PEAK, MIN_SOAK_SECONDS, PHYSICAL, REQUIRED_COST,
    REQUIRED_MODES, REQUIRED_SAFETY, RESERVE, TARGET, USABLE_DISK, limit_u64,
};

#[test]
fn positive_boundary_fixture_is_only_eligible_for_review() {
    let fixture = Fixture::new();
    assert_eq!(fixture.plan.target_logical_bytes, TARGET);
    assert_eq!(fixture.plan.reserve_percent, RESERVE);
    let limits = fixture.plan.limits.as_ref().expect("frozen limits");
    assert_eq!(limits.min_soak_seconds, MIN_SOAK_SECONDS);
    assert_eq!(limits.min_durable_payload_bps, MIN_DURABLE_PAYLOAD_BPS);
    assert_eq!(limits.max_commit_p99_us, MAX_COMMIT_P99_US);
    assert_eq!(limits.max_point_p99_us, MAX_POINT_P99_US);
    assert_eq!(limits.max_cold_open_ms, MAX_COLD_OPEN_MS);
    assert_eq!(limits.max_recovery_ms, MAX_RECOVERY_MS);
    assert_eq!(limits.max_audit_ms, MAX_AUDIT_MS);
    assert_eq!(limits.max_backup_ms, MAX_BACKUP_MS);
    assert_eq!(limits.max_restore_ms, MAX_RESTORE_MS);
    assert_eq!(limits.max_peak_rss_bytes, MAX_PEAK_RSS_BYTES);
    assert_eq!(fixture.drill.head, HEAD);
    assert_eq!(fixture.drill.events, EVENTS);
    assert_eq!(fixture.drill.logical_payload_bytes, TARGET);
    assert_eq!(fixture.drill.physical_bytes, PHYSICAL);
    assert_eq!(fixture.drill.minimum_peak_bytes, MIN_PEAK);
    assert_eq!(fixture.evidence.dataset.logical_retained_bytes, TARGET);
    assert_eq!(USABLE_DISK, 16_000_000_000_000);
    assert_eq!(limit_u64(&fixture.plan, "peak_disk_bytes"), USABLE_DISK);

    let review = fixture.review().expect("positive review");
    assert_eq!(review.outcome, AssessmentOutcome::EligibleForReview);
    assert!(review.blockers.is_empty(), "{:?}", review.blockers);
    assert_eq!(review.missing_logical_bytes, 0);
    let assessment = review.assessment.as_ref().expect("assessment");
    assert_eq!(assessment.outcome, AssessmentOutcome::EligibleForReview);
    assert_eq!(assessment.gate, "qoredb.single-node.v1");
    assert_eq!(assessment.checks.len(), 46);
    assert_eq!(assessment.missing, 0);
    assert_eq!(assessment.refuted, 0);
    assert_eq!(assessment.eligible, 46);
    assert!(assessment.eligible_for_review());
    assert!(assessment.failures().next().is_none());
    assert!(
        assessment
            .checks
            .iter()
            .all(|check| check.mandatory && check.status == CheckStatus::Eligible)
    );

    let serialized = serde_json::to_value(&review).expect("review json");
    assert_eq!(serialized["outcome"], "eligible_for_review");
    assert_eq!(serialized.as_object().expect("object").len(), 4);
    for absent in ["published", "approved", "deployed", "qualified"] {
        assert!(serialized.get(absent).is_none(), "{absent}");
    }

    let described = fixture.plan.describe().expect("description");
    assert_eq!(described["profile"], PROFILE);
    assert_eq!(described["qualification_evidence"], false);
    assert_eq!(described["deployment_authorized"], false);
    assert_eq!(described["limits_configured"], true);
    assert_eq!(described["field_gate"]["domain"], "qoredb.single-node");
    assert_eq!(
        described["field_gate"]["checks"].as_array().unwrap().len(),
        46
    );
    assert_eq!(described["required_bounds"].as_array().unwrap().len(), 11);
    assert_eq!(
        described["sizing_scenarios_not_evidence"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}

#[test]
fn default_plan_is_unfrozen_until_limits_are_staged() {
    let plan = qoredb_goals::release::Plan::parse(DEFAULT).expect("default plan");
    assert_eq!(plan.target_logical_bytes, TARGET);
    assert_eq!(plan.reserve_percent, 20);
    assert!(plan.limits.is_none());
    assert_eq!(plan.name(), format!("{}-rc.1", env!("CARGO_PKG_VERSION")));
    let gate = plan.gate().expect("default gate");
    assert_eq!(gate.checks.len(), 24);
    assert!(gate.checks.iter().all(|check| check.mandatory));
    let described = plan.describe().expect("default description");
    assert_eq!(described["limits_configured"], false);
    assert_eq!(described["qualification_evidence"], false);
    assert_eq!(described["deployment_authorized"], false);
    assert!(described["required_bounds"].is_null());
}

#[test]
fn release_gate_requires_boundaries_units_and_all_checks() {
    let fixture = Fixture::new();
    let gate = fixture.plan.gate().expect("gate");
    assert_eq!(gate.domain, "qoredb.single-node");
    assert_eq!(gate.version, "v1");
    assert_eq!(gate.id(), "qoredb.single-node.v1");
    assert_eq!(gate.checks.len(), 46);
    assert!(gate.checks.iter().all(|check| check.mandatory));
    let ids: BTreeSet<&str> = gate.checks.iter().map(|check| check.id.as_str()).collect();
    assert_eq!(ids.len(), gate.checks.len());
    let rule = |id: &str| {
        gate.checks
            .iter()
            .find(|check| check.id == id)
            .unwrap_or_else(|| panic!("missing check {id}"))
            .rule
            .clone()
    };
    assert_eq!(rule("structure"), CheckRule::EvidenceStructure);
    assert_eq!(
        rule("capacity"),
        CheckRule::MinimumLogicalRetainedBytes { bytes: TARGET }
    );
    assert_eq!(
        rule("source"),
        CheckRule::SourceKindIn {
            allowed: vec![SourceKind::RepresentativeCopy, SourceKind::ApprovedTrace]
        }
    );
    assert_eq!(rule("read_only"), CheckRule::DatasetReadOnly);
    assert_eq!(rule("review"), CheckRule::RepresentativeReviewed);
    assert_eq!(rule("semantics"), CheckRule::DatasetSemanticsComplete);
    assert_eq!(rule("runner"), CheckRule::AuditedRunner);
    assert_eq!(rule("labels"), CheckRule::LabelProvenance);
    assert_eq!(rule("sync"), CheckRule::FsSyncRequired);
    assert_eq!(
        rule("cold"),
        CheckRule::ColdStateIn {
            allowed: vec![ColdState::ColdOpen, ColdState::Mixed]
        }
    );
    assert_eq!(
        rule("modes"),
        CheckRule::ModesInclude {
            modes: REQUIRED_MODES.to_vec()
        }
    );
    assert_eq!(rule("boundary"), CheckRule::BoundaryDeclared);
    assert_eq!(rule("integrity"), CheckRule::IntegrityProfileDeclared);
    assert_eq!(rule("restore"), CheckRule::BackupRestoreVerified);
    assert_eq!(rule("coverage"), CheckRule::CoverageDeclared);
    assert_eq!(rule("outcomes"), CheckRule::OutcomeAccountingComplete);
    assert_eq!(
        rule("cost"),
        CheckRule::AccountingIncludes {
            categories: REQUIRED_COST
                .iter()
                .map(|name| (*name).to_string())
                .collect()
        }
    );
    assert_eq!(
        rule("safety"),
        CheckRule::SafetyChecksInclude {
            names: REQUIRED_SAFETY
                .iter()
                .map(|name| (*name).to_string())
                .collect()
        }
    );
    let suite_names: Vec<&str> = SUITES.iter().map(|(name, _)| *name).collect();
    assert_eq!(suite_names, EXPECTED_SUITES.to_vec());
    for name in EXPECTED_SUITES {
        assert_eq!(rule(name), CheckRule::VerifiedSuite { name: name.into() });
    }
    for spec in METRIC_SPECS {
        assert_eq!(
            rule(&format!("{}.unit", spec.name)),
            CheckRule::MetricUnit {
                name: spec.name.into(),
                unit: spec.unit.into()
            }
        );
        assert_eq!(
            rule(&format!("{}.bound", spec.name)),
            CheckRule::BoundSatisfied {
                names: vec![spec.name.into()],
                direction: Some(spec.direction)
            }
        );
    }
}

#[test]
fn qoredb_gate_mandatory_pb_floor_is_unchanged() {
    let floor = 2_000_000_000_000_000;
    assert_eq!(FLOOR_LOGICAL_RETAINED_BYTES, floor);
    let gate = qoredb_gate();
    assert_eq!(QOREDB_DOMAIN, "qoredb.multi-pb");
    assert_eq!(gate.id(), "qoredb.multi-pb.v1");
    assert!(gate.checks.iter().all(|check| check.mandatory));
    let floor_check = gate
        .checks
        .iter()
        .find(|check| check.id == "logical_floor_multi_pb")
        .expect("multi-PB floor check");
    assert_eq!(
        floor_check.rule,
        CheckRule::MinimumLogicalRetainedBytes { bytes: floor }
    );
    let source_check = gate
        .checks
        .iter()
        .find(|check| check.id == "source_not_synthetic_screen")
        .expect("multi-PB source check");
    assert_eq!(
        source_check.rule,
        CheckRule::SourceKindIn {
            allowed: vec![SourceKind::ApprovedTrace, SourceKind::RepresentativeCopy]
        }
    );

    let fixture = Fixture::new();
    let assessment = evaluate(&gate, &fixture.evidence).expect("multi-PB gate");
    assert_eq!(assessment.outcome, AssessmentOutcome::Refuted);
    let floor_status = assessment
        .checks
        .iter()
        .find(|check| check.id == "logical_floor_multi_pb")
        .expect("floor result")
        .status
        .clone();
    assert_eq!(floor_status, CheckStatus::Refuted);
}
