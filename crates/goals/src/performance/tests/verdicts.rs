//! Direction-correct verdicts, noise bands, absolute bounds and evidence
//! handling, all from synthetic timing reports.

use std::cell::RefCell;
use std::rc::Rc;

use super::super::compare::{self, Verdict};
use super::super::plan::{self, MetricId, Mode};
use super::super::{Side, Target};
use super::harness::{Log, Spec, compare_with, honest_pair, steady};
use super::support::{Anomaly, Behaviour, Sample, artifact, check, mode_of, sha};

#[test]
fn noise_within_tolerance_passes() {
    let (plan, _) = plan::load(None).unwrap();
    let candidate = Sample {
        txns_per_s: 203.0,
        commit_p95: 392,
        commit_p99: 880,
        point_p95: 118,
        point_p99: 295,
        file_bytes: 695_000,
        recover: 0.40,
        restart: 0.60,
    };
    let run = honest_pair(&plan, vec![Sample::steady(); 3], vec![candidate; 3])
        .expect("honest reports are accepted");
    assert_eq!(run.outcome.status, "passed");
    let scenario = &run.outcome.scenarios[0];
    assert_eq!(scenario.status, "passed");
    let concurrent = mode_of(scenario, Mode::Concurrent);
    assert!(concurrent.gated);
    assert_eq!(concurrent.status, "unchanged");
    for check in &concurrent.checks {
        assert_ne!(
            check.verdict,
            Verdict::Regressed,
            "{}",
            check.metric.label()
        );
    }
    let throughput = check(concurrent, MetricId::CommittedTxnsPerS);
    assert_eq!(throughput.baseline_median, Some(200.0));
    assert_eq!(throughput.candidate_median, Some(203.0));
    assert!(!mode_of(scenario, Mode::Serial).gated);
}

#[test]
fn gated_regression_fails_the_check() {
    let (plan, _) = plan::load(None).unwrap();
    let candidate = Spec::candidate(vec![Sample::steady(); 3])
        .modes(Sample::steady(), Sample::with_rate(150.0));
    let run = compare_with(&plan, Spec::steady(vec![Sample::steady(); 3]), candidate)
        .expect("honest reports are accepted");
    assert_eq!(run.outcome.status, "failed");
    let concurrent = mode_of(&run.outcome.scenarios[0], Mode::Concurrent);
    let throughput = check(concurrent, MetricId::CommittedTxnsPerS);
    assert_eq!(throughput.verdict, Verdict::Regressed);
    assert!(throughput.change_permille.unwrap() <= -200);
    assert!(
        run.outcome
            .failures
            .iter()
            .any(|line| line.contains("committed_txns_per_s") && line.contains("concurrent"))
    );
}

#[test]
fn measured_only_regression_is_observed_but_not_gated() {
    let (plan, _) = plan::load(None).unwrap();
    let candidate = Spec::candidate(vec![Sample::steady(); 3])
        .modes(Sample::with_rate(150.0), Sample::steady());
    let run = compare_with(&plan, Spec::steady(vec![Sample::steady(); 3]), candidate)
        .expect("honest reports are accepted");
    assert_eq!(run.outcome.status, "passed");
    let scenario = &run.outcome.scenarios[0];
    assert_eq!(mode_of(scenario, Mode::Serial).status, "regressed");
    assert_eq!(mode_of(scenario, Mode::Concurrent).status, "unchanged");
}

#[test]
fn gain_is_reported_as_improvement() {
    let (plan, _) = plan::load(None).unwrap();
    let candidate = Spec::candidate(vec![Sample::steady(); 3])
        .modes(Sample::steady(), Sample::with_rate(250.0));
    let run = compare_with(&plan, Spec::steady(vec![Sample::steady(); 3]), candidate)
        .expect("honest reports are accepted");
    assert_eq!(run.outcome.status, "passed");
    let concurrent = mode_of(&run.outcome.scenarios[0], Mode::Concurrent);
    assert_eq!(
        check(concurrent, MetricId::CommittedTxnsPerS).verdict,
        Verdict::Improved
    );
    assert_eq!(
        check(concurrent, MetricId::CommittedTxnsPerS).change_permille,
        Some(250)
    );
}

#[test]
fn absolute_floor_is_enforced() {
    let (plan, _) = plan::load(None).unwrap();
    let candidate =
        Spec::candidate(vec![Sample::steady(); 3]).modes(Sample::steady(), Sample::with_rate(24.0));
    let run = compare_with(
        &plan,
        Spec::steady(vec![Sample::with_rate(25.0); 3]),
        candidate,
    )
    .expect("honest reports are accepted");
    let concurrent = mode_of(&run.outcome.scenarios[0], Mode::Concurrent);
    let throughput = check(concurrent, MetricId::CommittedTxnsPerS);
    assert_eq!(throughput.verdict, Verdict::Regressed);
    assert!(throughput.detail.contains("floor"), "{}", throughput.detail);
}

#[test]
fn storage_efficiency_cap_is_enforced() {
    let (plan, _) = plan::load(None).unwrap();
    let bloated = Sample {
        file_bytes: 9 * 262_144,
        ..Sample::steady()
    };
    let candidate = Spec::candidate(vec![Sample::steady(); 3]).modes(Sample::steady(), bloated);
    let run = compare_with(&plan, Spec::steady(vec![Sample::steady(); 3]), candidate)
        .expect("honest reports are accepted");
    let concurrent = mode_of(&run.outcome.scenarios[0], Mode::Concurrent);
    let efficiency = check(concurrent, MetricId::BytesPerLogicalByte);
    assert_eq!(efficiency.verdict, Verdict::Regressed);
    assert!(efficiency.detail.contains("cap"), "{}", efficiency.detail);
}

#[test]
fn failed_run_is_incomplete_and_never_zero_filled() {
    let (plan, _) = plan::load(None).unwrap();
    let candidate =
        Spec::candidate(vec![Sample::steady(); 3]).behaviour(Behaviour::anomaly(Anomaly::Failed));
    let run = compare_with(&plan, Spec::steady(vec![Sample::steady(); 3]), candidate)
        .expect("a failed run still yields a report");
    assert_eq!(run.outcome.status, "incomplete");
    let scenario = &run.outcome.scenarios[0];
    assert_eq!(scenario.status, "incomplete");
    assert_eq!(scenario.pairs.len(), 1);
    assert_eq!(scenario.pairs[0].candidate.status, "failed");
    let concurrent = mode_of(scenario, Mode::Concurrent);
    for check in &concurrent.checks {
        assert_eq!(check.verdict, Verdict::Missing);
        assert!(check.candidate_median.is_none());
        assert!(check.change_permille.is_none());
        assert!(check.pairing.is_none());
    }
    assert!(!scenario.pairs[0].candidate.report_path.is_empty());
}

#[test]
fn measurement_error_keeps_the_run_already_measured() {
    let (plan, _) = plan::load(None).unwrap();
    let behaviour = Behaviour {
        anomaly: Anomaly::None,
        fail_at: Some(0),
    };
    let candidate = Spec::candidate(vec![Sample::steady(); 3]).behaviour(behaviour);
    let run = compare_with(&plan, Spec::steady(vec![Sample::steady(); 3]), candidate)
        .expect("an infrastructure error is not a forged report");
    assert_eq!(run.outcome.status, "incomplete");
    let scenario = &run.outcome.scenarios[0];
    assert_eq!(scenario.partial.len(), 1);
    assert_eq!(scenario.failed_runs.len(), 1);
    assert!(
        scenario.failed_runs[0]
            .error
            .contains("synthetic measurement failure")
    );
    let preserved = &scenario.partial[0].report_path;
    assert!(
        std::path::Path::new(preserved).is_file(),
        "report kept at {preserved}"
    );
    assert!(scenario.pairs.is_empty());
}

#[test]
fn forged_reports_are_rejected() {
    let (plan, _) = plan::load(None).unwrap();
    for (anomaly, expected) in [
        (Anomaly::ForgeFingerprint, "different generated workload"),
        (Anomaly::ForgeBinary, "different executable"),
        (Anomaly::ForgeWork, "not the measurement directory"),
        (Anomaly::ForgeGroup, "not 8"),
        (Anomaly::NoPublication, "no publication counters"),
        (Anomaly::WrongCount, "inconsistent bench-server"),
    ] {
        let candidate =
            Spec::candidate(vec![Sample::steady(); 3]).behaviour(Behaviour::anomaly(anomaly));
        let error = compare_with(&plan, Spec::steady(vec![Sample::steady(); 3]), candidate)
            .expect_err("forged evidence is refused");
        assert!(error.to_string().contains(expected), "{anomaly:?}: {error}");
    }
}

#[test]
fn partial_odd_number_of_pairs_cannot_stand_in_for_a_complete_run() {
    let (plan, _) = plan::load(None).unwrap();
    let partial = Spec::candidate(vec![Sample::steady(); 3]).behaviour(Behaviour {
        fail_at: Some(1),
        ..Behaviour::honest()
    });
    let run = compare_with(&plan, Spec::steady(vec![Sample::steady(); 3]), partial).unwrap();
    let scenario = &run.outcome.scenarios[0];
    assert_eq!(scenario.pairs.len(), 1);
    assert_eq!(scenario.status, "incomplete");
    for check in &mode_of(scenario, Mode::Concurrent).checks {
        assert_eq!(check.verdict, Verdict::Missing);
        assert!(check.baseline_median.is_none() && check.candidate_median.is_none());
    }
}

#[test]
fn reject_edits_to_preserved_metrics_even_with_unchanged_identity() {
    let (plan, _) = plan::load(None).unwrap();
    let run = steady(&plan).unwrap();
    run.outcome.verify_files().unwrap();
    let file = &run.outcome.scenarios[0].pairs[0].candidate.report_path;
    let bytes = std::fs::read(file).unwrap();
    let report = serde_json::from_slice(&bytes).unwrap();
    let mut changed: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    changed["runs"][0]["latencies"][0]["p95_us"] = serde_json::json!(1);
    std::fs::write(file, serde_json::to_vec_pretty(&changed).unwrap()).unwrap();
    assert!(super::super::Measured::capture(report).is_err());
    assert!(run.outcome.verify_files().is_err());
}

#[test]
fn missing_preserved_report_is_incomplete_not_success() {
    let (plan, _) = plan::load(None).unwrap();
    let candidate = Spec::candidate(vec![Sample::steady(); 3])
        .behaviour(Behaviour::anomaly(Anomaly::MissingReport));
    let run = compare_with(&plan, Spec::steady(vec![Sample::steady(); 3]), candidate)
        .expect("a missing preserved file is not forged evidence");
    assert_eq!(run.outcome.status, "incomplete");
    assert!(
        run.outcome
            .failures
            .iter()
            .any(|line| line.contains("report.json")),
        "{:?}",
        run.outcome.failures
    );
}

#[test]
fn same_executable_is_allowed() {
    let (plan, _) = plan::load(None).unwrap();
    let control = Spec::steady(vec![Sample::steady(); 3]);
    let candidate = Spec {
        sha: 'a',
        path: "/same/qoredb".into(),
        ..Spec::candidate(vec![Sample::steady(); 3])
    };
    let run =
        compare_with(&plan, control, candidate).expect("same executable is a valid noise run");
    assert_eq!(run.outcome.status, "passed");
}

#[test]
fn runs_alternate_first_and_use_the_declared_group_sizes() {
    let (plan, _) = plan::load(None).unwrap();
    let run = steady(&plan).expect("honest reports are accepted");
    let sides: Vec<Side> = run.log.borrow().iter().map(|(side, _)| *side).collect();
    let alternating = [
        Side::Baseline,
        Side::Candidate,
        Side::Candidate,
        Side::Baseline,
        Side::Baseline,
        Side::Candidate,
    ];
    assert_eq!(sides.len(), 12);
    for (index, side) in sides.iter().enumerate() {
        assert_eq!(*side, alternating[index % alternating.len()]);
    }
    let names: Vec<String> = run
        .log
        .borrow()
        .iter()
        .map(|(_, path)| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names[0], "r01-baseline");
    assert_eq!(names[1], "r01-candidate");
    assert_eq!(names[2], "r02-candidate");
    assert_eq!(names[3], "r02-baseline");
    assert_eq!(names[4], "r03-baseline");
    assert_eq!(names[5], "r03-candidate");
    assert_eq!(run.outcome.scenarios.len(), 2);
    for scenario in &run.outcome.scenarios {
        for pair in &scenario.pairs {
            assert_eq!(pair.baseline.group_size, 1);
            assert_eq!(pair.candidate.group_size, 8);
            assert_eq!(
                pair.baseline.workload_fingerprint,
                scenario.workload_fingerprint
            );
            assert_eq!(
                pair.candidate.workload_fingerprint,
                scenario.workload_fingerprint
            );
            assert_eq!(pair.baseline.report_sha256.len(), 64);
            assert_eq!(pair.candidate.report_sha256.len(), 64);
            assert!(std::path::Path::new(&pair.baseline.report_path).is_file());
        }
    }
}

#[test]
fn noise_band_absorbs_tiny_absolute_changes() {
    let (plan, _) = plan::load(None).unwrap();
    let baseline = Sample {
        point_p95: 150,
        ..Sample::steady()
    };
    let jittered = Sample {
        point_p95: 170,
        ..Sample::steady()
    };
    let run = honest_pair(&plan, vec![baseline; 3], vec![jittered; 3])
        .expect("honest reports are accepted");
    let concurrent = mode_of(&run.outcome.scenarios[0], Mode::Concurrent);
    let latency = check(concurrent, MetricId::PointP95Us);
    assert_eq!(latency.verdict, Verdict::Unchanged);
    assert!(latency.detail.contains("noise band"), "{}", latency.detail);

    let worse = Sample {
        point_p95: 300,
        ..Sample::steady()
    };
    let run =
        honest_pair(&plan, vec![baseline; 3], vec![worse; 3]).expect("honest reports are accepted");
    let concurrent = mode_of(&run.outcome.scenarios[0], Mode::Concurrent);
    assert_eq!(
        check(concurrent, MetricId::PointP95Us).verdict,
        Verdict::Regressed
    );
}

#[test]
fn median_requires_an_odd_complete_sample() {
    assert_eq!(compare::median_odd(vec![3.0, 1.0, 2.0]), Some(2.0));
    assert_eq!(compare::median_odd(vec![1.0, 2.0]), None);
    assert_eq!(compare::median_odd(Vec::new()), None);
}

#[test]
fn grouped_candidate_records_publication_counters() {
    let (plan, _) = plan::load(None).unwrap();
    let run = steady(&plan).expect("honest reports are accepted");
    let pair = &run.outcome.scenarios[0].pairs[0];
    assert!(pair.baseline.modes[0].publication.is_none());
    let counters = pair
        .candidate
        .modes
        .iter()
        .map(|mode| mode.publication.as_ref().expect("group 8 records counters"))
        .collect::<Vec<_>>();
    for row in counters {
        assert_eq!(row.group_size, 8);
        assert_eq!(row.requests, row.durable_commits);
        assert_eq!(row.failed, 0);
    }
}

#[test]
fn sample_spec_uses_distinct_executables_by_default() {
    let (plan, _) = plan::load(None).unwrap();
    let run = steady(&plan).expect("honest reports are accepted");
    let pair = &run.outcome.scenarios[0].pairs[0];
    assert_ne!(pair.baseline.binary.sha256, pair.candidate.binary.sha256);
}

#[test]
fn target_artifact_is_the_trusted_identity() {
    let control = Spec::steady(vec![Sample::steady(); 3]);
    let expected = artifact(&sha(control.sha), &format!("{}-baseline", control.path));
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    let target = control.build(Side::Baseline, &log);
    let observed = target.artifact();
    assert_eq!(observed.path, expected.path);
    assert_eq!(observed.sha256, expected.sha256);
    assert_eq!(observed.bytes, expected.bytes);
}
