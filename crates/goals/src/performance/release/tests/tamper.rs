//! Tampered metrics, verdicts, pins, inputs, paths and incomplete evidence.

use std::cell::Cell;

use qoredb_goals::GoalError;
use serde_json::json;

use super::fixture;
use crate::bench_server::report::Report as BenchReport;
use crate::performance::Side;
use crate::performance::compare::{FailedRunRow, Verdict};
use crate::performance::release;

fn assert_rejected(fixture: &fixture::Fixture) {
    let result = fixture.replay();
    assert!(result.is_err(), "tampered report was accepted: {result:?}");
}

#[test]
fn tampered_embedded_metrics_and_verdicts_are_rejected() {
    let fixture = fixture::steady();
    assert_rejected(&fixture.with_report(|report| {
        report.scenarios[0].modes[1].checks[0].baseline_median = Some(1.0);
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.scenarios[0].modes[1].checks[3].candidate_median = Some(2.0);
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.scenarios[0].modes[1].checks[0].verdict = Verdict::Regressed;
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.scenarios[0].modes[1].status = "regressed".into();
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.scenarios[0].modes[1].checks[0].tolerance_percent = 20.0;
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.status = "failed".into();
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.failures.push("fabricated failure".into());
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.scenarios[0].status = "failed".into();
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.scenarios[0].shape.commits += 1;
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.scenarios[0].workload_fingerprint = "0".repeat(64);
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.same_executable = true;
    }));
}

#[test]
fn tampered_preserved_report_digest_size_and_metrics_are_rejected() {
    let fixture = fixture::steady();
    let rel = "01/r01-candidate/report.json";
    assert_rejected(&fixture.with_bench(rel, |bench| {
        bench.runs[1].latencies[0].p95_us += 10;
    }));
    assert_rejected(&fixture.with_bench_digest_updated(rel, |bench| {
        bench.runs[1].latencies[0].p95_us += 10;
    }));
    assert_rejected(&fixture.with_bench_digest_updated(rel, |bench| {
        bench.runs[1].status = "failed".into();
    }));
    assert_rejected(&fixture.with_bench_digest_updated(rel, |bench| {
        bench.work = "/elsewhere/01/r01-candidate".into();
    }));
    let mut malformed = fixture.clone();
    malformed.files.insert(rel.into(), b"not json".to_vec());
    assert_rejected(&malformed);
    let mut truncated = fixture.clone();
    truncated.files.insert(rel.into(), Vec::new());
    assert_rejected(&truncated);
}

#[test]
fn tampered_pins_and_subject_binding_are_rejected() {
    let fixture = fixture::steady();
    assert_rejected(&fixture.with_report(|report| {
        report.plan.sha256 = "0".repeat(64);
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.plan.bytes += 1;
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.plan.path.clear();
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.control.binary.sha256 = "c".repeat(64);
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.candidate.binary.sha256 = "c".repeat(64);
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.scenarios[0].pairs[0].baseline.report_sha256 = "0".repeat(64);
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.modes[0].gated = true;
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.repetitions = 7;
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.control.group_size = 1;
    }));

    let bytes = fixture.candidate_bytes;
    let raw = &fixture.raw;
    assert!(
        release::summary(&"c".repeat(64), bytes, raw, |path| {
            fixture
                .files
                .get(path)
                .cloned()
                .ok_or_else(|| GoalError::NotFound(path.into()))
        })
        .is_err()
    );
    assert!(
        release::summary(&fixture.candidate_sha256, bytes + 1, raw, |path| {
            fixture
                .files
                .get(path)
                .cloned()
                .ok_or_else(|| GoalError::NotFound(path.into()))
        })
        .is_err()
    );
    assert!(
        release::summary("not-a-sha", bytes, raw, |path| {
            fixture
                .files
                .get(path)
                .cloned()
                .ok_or_else(|| GoalError::NotFound(path.into()))
        })
        .is_err()
    );
}

#[test]
fn malformed_inputs_and_rewritten_encoding_are_rejected() {
    let fixture = fixture::steady();
    let call = |raw: &[u8]| {
        release::summary(
            &fixture.candidate_sha256,
            fixture.candidate_bytes,
            raw,
            |path| {
                fixture
                    .files
                    .get(path)
                    .cloned()
                    .ok_or_else(|| GoalError::NotFound(path.into()))
            },
        )
    };
    assert!(call(b"").is_err());
    assert!(call(b"{").is_err());
    assert!(call(b"[]").is_err());
    let bad_schema = fixture.with_report(|report| report.schema = "other/v2".into());
    assert!(call(&bad_schema.raw).is_err());
    let bad_tool = fixture.with_report(|report| report.tool = "other tool".into());
    assert!(call(&bad_tool.raw).is_err());
    let bad_claim = fixture.with_report(|report| {
        report.nonqualification = "production qualified".into();
    });
    assert!(call(&bad_claim.raw).is_err());
    let bad_json = String::from_utf8(fixture.raw.clone()).unwrap().replace(
        "qoredb-goals/performance-report/v1",
        "qoredb-goals/performance-report/v2",
    );
    assert!(call(bad_json.as_bytes()).is_err());
}

#[test]
fn missing_or_reordered_callback_reports_are_rejected() {
    let fixture = fixture::steady();
    let mut missing = fixture.clone();
    missing.files.remove("02/r09-candidate/report.json");
    assert!(missing.replay().is_err());

    let mut reordered = fixture.clone();
    let first = reordered
        .files
        .remove("01/r01-baseline/report.json")
        .unwrap();
    let second = reordered
        .files
        .remove("01/r01-candidate/report.json")
        .unwrap();
    reordered
        .files
        .insert("01/r01-baseline/report.json".into(), second);
    reordered
        .files
        .insert("01/r01-candidate/report.json".into(), first);
    assert!(reordered.replay().is_err());

    let mut scenario_order = fixture.clone();
    let one = scenario_order
        .files
        .remove("01/r01-baseline/report.json")
        .unwrap();
    let two = scenario_order
        .files
        .remove("02/r01-baseline/report.json")
        .unwrap();
    scenario_order
        .files
        .insert("01/r01-baseline/report.json".into(), two);
    scenario_order
        .files
        .insert("02/r01-baseline/report.json".into(), one);
    assert!(scenario_order.replay().is_err());
}

#[test]
fn incomplete_partial_and_reordered_reports_are_refused_before_callback() {
    let fixture = fixture::steady();
    let cases = [
        fixture.with_report(|report| {
            report.scenarios[0].pairs.pop();
        }),
        fixture.with_report(|report| {
            let extra = report.scenarios[0].pairs[0].baseline.clone();
            report.scenarios[0].partial.push(extra);
        }),
        fixture.with_report(|report| {
            report.scenarios[0].failed_runs.push(FailedRunRow {
                side: Side::Baseline,
                repetition: 1,
                order: 0,
                parent: "/missing".into(),
                error: "failed".into(),
            });
        }),
        fixture.with_report(|report| {
            report.scenarios[0].problems.push("problem".into());
        }),
        fixture.with_report(|report| {
            report.scenarios[0].pairs.swap(0, 1);
        }),
        fixture.with_report(|report| {
            report.scenarios.swap(0, 1);
        }),
        fixture.with_report(|report| {
            let pair = &mut report.scenarios[0].pairs[0];
            std::mem::swap(&mut pair.baseline, &mut pair.candidate);
        }),
        fixture.with_report(|report| {
            report.scenarios[0].pairs[0].baseline.order = 1;
        }),
        fixture.with_report(|report| {
            report.status = "incomplete".into();
        }),
    ];
    for case in cases {
        let calls = Cell::new(0usize);
        let result = release::summary(
            &case.candidate_sha256,
            case.candidate_bytes,
            &case.raw,
            |path| {
                calls.set(calls.get() + 1);
                case.files
                    .get(path)
                    .cloned()
                    .ok_or_else(|| GoalError::NotFound(path.into()))
            },
        );
        assert!(
            result.is_err(),
            "incomplete report was accepted: {result:?}"
        );
        assert_eq!(calls.get(), 0, "refused report still invoked the callback");
    }
}

#[test]
fn partial_path_relocation_is_rejected() {
    let fixture = fixture::steady();
    assert_rejected(&fixture.with_report(|report| {
        report.scenarios[0].pairs[0].baseline.report_path =
            "/elsewhere/01/r01-baseline/report.json".into();
    }));
    assert_rejected(&fixture.with_report(|report| {
        report.work = "/elsewhere".into();
    }));
    assert_rejected(&fixture.with_bench_digest_updated(
        "01/r01-baseline/report.json",
        |bench: &mut BenchReport| {
            bench.work = "/relocated/only-this-run".into();
        },
    ));
}

#[test]
fn negative_evidence_tampered_to_look_passing_is_rejected() {
    let negative = fixture::gated_regression();
    let result = negative.replay().expect("honest negative report is valid");
    assert_eq!(result["status"], json!("failed"));
    assert_eq!(result["passed"], json!(false));

    let disguised = negative.with_report(|report| {
        report.status = "passed".into();
        report.failures.clear();
        for scenario in &mut report.scenarios {
            scenario.status = "passed".into();
            for mode in &mut scenario.modes {
                mode.status = "unchanged".into();
                for check in &mut mode.checks {
                    check.verdict = Verdict::Unchanged;
                    check.detail.clear();
                }
            }
        }
    });
    assert!(
        disguised.replay().is_err(),
        "negative evidence was made to pass"
    );

    let metric_disguise = negative.with_report(|report| {
        for mode in &mut report.scenarios[0].modes {
            for check in &mut mode.checks {
                if check.metric == crate::performance::plan::MetricId::CommittedTxnsPerS {
                    check.verdict = Verdict::Unchanged;
                    check.candidate_median = check.baseline_median;
                    check.change_permille = Some(0);
                    check.detail.clear();
                }
            }
        }
    });
    assert!(metric_disguise.replay().is_err());
}
