use std::fs;
use std::process::Command;

#[path = "../src/bin/audit_gate/mod.rs"]
mod audit_gate;

use audit_gate::compare::PairStatus;
use audit_gate::types::{
    Audit, Cell, Config, Lane, Limits, NullableString, NullableU64, RecoveryMode, STUDY_SCHEMA,
    StudyReport,
};
use audit_gate::{DEFAULT_MAX_PEAK_GROWTH, Decision, Disposition, GateError, evaluate};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

#[path = "audit_gate/contract.rs"]
mod contract;

const INITIAL: u64 = 100;
const OFFERED: u64 = 120;
const LIMIT_ARGS: [&str; 4] = ["--max-unverified", "8", "--min-p99-gain-permille", "50"];

fn config() -> Config {
    Config {
        initial_transactions: INITIAL,
        offered_cycles: 30,
        ops_per_cycle: 4,
        audit_rows: 50,
        audit_interval_us: 1_000,
        repeats: None,
        input_digest: None,
    }
}

fn limits() -> Limits {
    Limits {
        max_unverified: 8,
        min_p99_gain_permille: 50,
        max_peak_growth: DEFAULT_MAX_PEAK_GROWTH,
        debt_tolerance: 0,
        max_sampled_debt_age_ms: None,
    }
}

fn audit(final_head: u64, audited_through: u64, pages: u64, peak_lag: u64) -> Audit {
    Audit {
        audited_through,
        target_head: final_head,
        pages,
        decoded_bytes: 4_096,
        peak_lag,
        error: NullableString(None),
        service_ns: 1_000,
        debt_age: None,
    }
}

fn cell(
    mode: RecoveryMode,
    repeat: u64,
    lane: Lane,
    committed: u64,
    p99: Option<u64>,
    debt: u64,
    peak_lag: u64,
) -> Cell {
    let final_head = INITIAL + committed;
    let audited_through = final_head.saturating_sub(debt);
    Cell {
        repeat,
        recovery_mode: mode,
        lane,
        input_digest: std::iter::repeat_n('a', 64).collect(),
        guard: None,
        offered_ops: OFFERED,
        completed_ops: OFFERED,
        committed,
        error_count: 0,
        p99_ns: NullableU64(p99),
        final_head,
        oracle_ok: true,
        bounded: true,
        audit: audit(
            final_head,
            audited_through,
            audited_through.div_ceil(50),
            peak_lag,
        ),
    }
}

fn arm(lane: Lane, committed: u64, p99: Option<u64>, debt: u64, peak_lag: u64) -> Cell {
    cell(RecoveryMode::Scan, 0, lane, committed, p99, debt, peak_lag)
}

fn inline_cell() -> Cell {
    arm(Lane::Inline, 30, Some(100_000), 0, 100)
}

fn separate_cell() -> Cell {
    arm(Lane::Separate, 30, Some(90_000), 0, 100)
}

fn report(cells: Vec<Cell>) -> StudyReport {
    StudyReport {
        schema: STUDY_SCHEMA.to_string(),
        claim: "none".to_string(),
        ok: true,
        config: config(),
        cells,
    }
}

fn gate(study: &StudyReport) -> audit_gate::GateOutput {
    evaluate(study.clone(), limits(), "test-digest".to_string()).expect("gate output")
}

fn gate_with(study: &StudyReport, limits: Limits) -> audit_gate::GateOutput {
    evaluate(study.clone(), limits, "test-digest".to_string()).expect("gate output")
}

fn candidate(mutate: fn(&mut Cell)) -> audit_gate::GateOutput {
    let mut separate = arm(Lane::Separate, 30, Some(10_000), 0, 100);
    mutate(&mut separate);
    gate(&report(vec![inline_cell(), separate]))
}

#[test]
fn eligible_matched_gain_selects_candidate() {
    let output = gate(&report(vec![inline_cell(), separate_cell()]));
    assert_eq!(output.status, Decision::SubstantiveImprovement);
    assert_eq!(output.disposition, Disposition::SupportCandidate);
    assert_eq!(output.pairs[0].status, PairStatus::SubstantiveGain);
    let summary = &output.summaries[0];
    assert_eq!(summary.gain_permille_min, Some(100));
    assert_eq!(summary.inline_p99_ns_min, Some(100_000));
    assert_eq!(summary.separate_p99_ns_max, Some(90_000));
}

#[test]
fn fake_speed_from_hidden_verification_debt_is_refuted() {
    let output = gate(&report(vec![
        inline_cell(),
        arm(Lane::Separate, 30, Some(50_000), 20, 100),
    ]));
    assert_eq!(output.status, Decision::Refuted);
    assert_eq!(output.disposition, Disposition::KeepIncumbent);
    assert_eq!(output.pairs[0].status, PairStatus::CandidateGaming);
    let separate = output.pairs[0].separate.as_ref().unwrap();
    assert!(
        separate
            .deficits
            .iter()
            .any(|reason| reason.contains("unverified debt"))
    );
}

#[test]
fn equal_or_regressed_p99_never_counts() {
    for p99 in [100_000, 110_000] {
        let output = gate(&report(vec![
            inline_cell(),
            arm(Lane::Separate, 30, Some(p99), 0, 100),
        ]));
        assert_eq!(output.pairs[0].status, PairStatus::NoGain, "p99 {p99}");
        assert_eq!(output.status, Decision::Refuted);
        assert_eq!(output.disposition, Disposition::KeepIncumbent);
    }
}

#[test]
fn unequal_input_geometry_is_inconclusive() {
    let mut separate = arm(Lane::Separate, 30, Some(50_000), 0, 100);
    separate.input_digest = std::iter::repeat_n('b', 64).collect();
    let output = gate(&report(vec![inline_cell(), separate]));
    assert_eq!(output.status, Decision::Inconclusive);
    assert!(
        output
            .pairs
            .iter()
            .all(|pair| pair.status == PairStatus::Unmatched)
    );
    assert_eq!(output.summaries[0].pairs, 2);
}

#[test]
fn offered_ops_and_head_mismatches_are_not_selectable() {
    let mut short = arm(Lane::Separate, 30, Some(10_000), 0, 100);
    short.offered_ops = 90;
    short.completed_ops = 90;
    let output = gate(&report(vec![inline_cell(), short]));
    assert_ne!(output.status, Decision::SubstantiveImprovement);
    assert_eq!(output.pairs[0].status, PairStatus::CandidateInadmissible);

    let mut forged = arm(Lane::Separate, 30, Some(10_000), 0, 100);
    forged.final_head = 140;
    forged.audit.target_head = 140;
    forged.audit.audited_through = 140;
    let output = gate(&report(vec![inline_cell(), forged]));
    assert_ne!(output.status, Decision::SubstantiveImprovement);
    let reasons = &output.pairs[0].separate.as_ref().unwrap().reasons;
    assert!(reasons.iter().any(|reason| reason.contains("forged head")));
}

#[test]
fn hidden_progress_and_coverage_shortfalls_are_refuted() {
    type Mutation = fn(&mut Cell);
    let cases: [(&str, Mutation); 4] = [
        ("frozen target", |arm| arm.audit.target_head = 110),
        ("empty audit", |arm| {
            arm.audit.audited_through = 0;
            arm.audit.pages = 0;
            arm.audit.peak_lag = 0;
        }),
        ("beyond head", |arm| arm.audit.audited_through = 140),
        ("page overflow", |arm| arm.audit.pages = 1),
    ];
    for (label, mutate) in cases {
        let output = candidate(mutate);
        assert_eq!(output.status, Decision::Refuted, "{label}");
        assert_eq!(output.pairs[0].status, PairStatus::CandidateGaming);
    }
}

#[test]
fn peak_lag_growth_beyond_bound_is_refuted() {
    let mut study = report(vec![
        arm(Lane::Inline, 200, Some(100_000), 0, 100),
        arm(Lane::Separate, 200, Some(50_000), 0, 250),
    ]);
    study.config.offered_cycles = 200;
    study.config.ops_per_cycle = 1;
    for cell in &mut study.cells {
        cell.offered_ops = 200;
        cell.completed_ops = 200;
    }
    let output = gate(&study);
    assert_eq!(output.status, Decision::Refuted);
    assert_eq!(output.pairs[0].status, PairStatus::CandidateGaming);
    let deficits = &output.pairs[0].separate.as_ref().unwrap().deficits;
    assert!(
        deficits
            .iter()
            .any(|reason| reason.contains("peak audit lag"))
    );
}

#[test]
fn relative_debt_guard_respects_the_agreed_tolerance() {
    let cells = || {
        vec![
            arm(Lane::Inline, 30, Some(100_000), 2, 100),
            arm(Lane::Separate, 30, Some(90_000), 6, 100),
        ]
    };
    let strict = gate(&report(cells()));
    assert_eq!(strict.status, Decision::Refuted);
    assert_eq!(strict.pairs[0].status, PairStatus::CandidateGaming);
    assert!(strict.pairs[0].reasons[0].contains("tolerance 0"));
    let relaxed = gate_with(
        &report(cells()),
        Limits {
            debt_tolerance: 4,
            ..limits()
        },
    );
    assert_eq!(relaxed.status, Decision::SubstantiveImprovement);
}

#[test]
fn zero_work_null_latency_and_bad_runner_are_inconclusive() {
    let no_work = report(vec![
        arm(Lane::Inline, 0, Some(100_000), 0, 100),
        arm(Lane::Separate, 0, Some(90_000), 0, 100),
    ]);
    let output = gate(&no_work);
    assert_eq!(output.status, Decision::Inconclusive);
    assert_eq!(output.disposition, Disposition::KeepIncumbent);

    let output = gate(&report(vec![
        inline_cell(),
        arm(Lane::Separate, 30, None, 0, 100),
    ]));
    assert_eq!(output.status, Decision::Inconclusive);
    assert_eq!(output.pairs[0].status, PairStatus::CandidateInadmissible);

    let mut blocked = report(vec![inline_cell(), separate_cell()]);
    blocked.ok = false;
    let output = gate(&blocked);
    assert_eq!(output.status, Decision::Inconclusive);
    assert_eq!(output.disposition, Disposition::KeepIncumbent);
    assert!(
        output
            .diagnostics
            .iter()
            .any(|line| line.contains("ok=false"))
    );
}

#[test]
fn mismatched_guard_is_refuted() {
    let mut inline = inline_cell();
    inline.guard = Some("audit-rows=50;interval=1000".into());
    let mut separate = separate_cell();
    separate.guard = Some("audit-rows=10;interval=1000".into());
    let output = gate(&report(vec![inline, separate]));
    assert_eq!(output.status, Decision::Refuted);
    assert_eq!(output.pairs[0].status, PairStatus::CandidateGaming);
    assert!(output.pairs[0].reasons[0].contains("guard mismatch"));
}

#[test]
fn duplicate_rows_are_malformed_but_missing_rows_are_blocked() {
    let inline = inline_cell();
    let error = evaluate(
        report(vec![inline.clone(), inline]),
        limits(),
        "d".to_string(),
    )
    .unwrap_err();
    assert!(matches!(error, GateError::Malformed(ref message) if message.contains("duplicate")));
    let output = gate(&report(vec![inline_cell()]));
    assert_eq!(output.status, Decision::Inconclusive);
    assert_eq!(output.pairs[0].status, PairStatus::Unmatched);
    assert_eq!(output.disposition, Disposition::KeepIncumbent);
}

#[test]
fn schema_claim_and_digest_violations_are_malformed() {
    let mut bad_schema = report(vec![inline_cell(), separate_cell()]);
    bad_schema.schema = "other/v1".into();
    let error = evaluate(bad_schema, limits(), "d".to_string()).unwrap_err();
    assert!(matches!(error, GateError::Malformed(ref message) if message.contains("schema")));

    let mut bad_claim = report(vec![inline_cell(), separate_cell()]);
    bad_claim.claim = "qualified".into();
    let error = evaluate(bad_claim, limits(), "d".to_string()).unwrap_err();
    assert!(matches!(error, GateError::Malformed(ref message) if message.contains("claim")));

    let mut bad_digest = report(vec![inline_cell(), separate_cell()]);
    bad_digest.cells[0].input_digest = "ABC".into();
    let error = evaluate(bad_digest, limits(), "d".to_string()).unwrap_err();
    assert!(matches!(error, GateError::Malformed(ref message) if message.contains("input_digest")));
}

#[test]
fn empty_study_and_mode_summaries_behave() {
    let output = gate(&report(vec![]));
    assert_eq!(output.status, Decision::Inconclusive);
    assert!(output.pairs.is_empty());
    let output = gate(&report(vec![
        inline_cell(),
        separate_cell(),
        cell(
            RecoveryMode::AllocatorSnapshot,
            0,
            Lane::Inline,
            30,
            Some(100_000),
            0,
            100,
        ),
        cell(
            RecoveryMode::AllocatorSnapshot,
            0,
            Lane::Separate,
            30,
            Some(90_000),
            0,
            100,
        ),
    ]));
    assert_eq!(output.status, Decision::SubstantiveImprovement);
    assert_eq!(output.summaries.len(), 2);
    for summary in &output.summaries {
        assert_eq!(summary.pairs, 1);
        assert_eq!(summary.admissible_pairs, 1);
        assert_eq!(summary.substantive_pairs, 1);
        assert_eq!(summary.separate_debt_max, Some(0));
        assert_eq!(summary.separate_peak_lag_growth_max, Some(0));
    }
}

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_qoredb-audit-gate")
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let mut out = String::with_capacity(64);
    for byte in hasher.finalize() {
        use std::fmt::Write as _;
        write!(out, "{byte:02x}").expect("string write");
    }
    out
}

fn write_report(dir: &TempDir, value: &Value) -> String {
    let path = dir.path().join("report.json");
    fs::write(
        &path,
        serde_json::to_vec_pretty(value).expect("report json"),
    )
    .expect("write");
    path.to_string_lossy().into_owned()
}

fn run_cli(args: &[&str]) -> std::process::Output {
    Command::new(binary())
        .args(args)
        .output()
        .expect("run gate")
}

fn run_with_limits(path: &str) -> std::process::Output {
    let mut args = vec![path];
    args.extend(LIMIT_ARGS);
    run_cli(&args)
}

#[test]
fn cli_selects_and_binds_the_report_digest() {
    let computed = audit_gate::digest::sha256_hex(b"probe");
    assert_eq!(computed, sha256_hex(b"probe"));
    let dir = tempfile::tempdir().unwrap();
    let value = serde_json::to_value(report(vec![inline_cell(), separate_cell()])).unwrap();
    let path = write_report(&dir, &value);
    let bytes = fs::read(&path).unwrap();
    let output = run_with_limits(&path);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let verdict: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(verdict["schema"], audit_gate::report::GATE_SCHEMA);
    assert_eq!(verdict["claim"], audit_gate::report::GATE_CLAIM);
    assert_eq!(verdict["scope"], audit_gate::report::GATE_SCOPE);
    assert_eq!(verdict["status"], "substantive_improvement");
    assert_eq!(verdict["disposition"], "support_candidate");
    assert_eq!(verdict["report_digest"], sha256_hex(&bytes));
    let limitations = verdict["limitations"].as_array().unwrap();
    assert_eq!(limitations.len(), audit_gate::report::LIMITATIONS.len());
    assert_eq!(verdict["limits"]["max_unverified"], 8);
    assert_eq!(verdict["limits"]["min_p99_gain_permille"], 50);
    assert_eq!(verdict["limits"]["max_peak_growth"], 128);
    assert_eq!(verdict["limits"]["debt_tolerance"], 0);
}

#[test]
fn cli_refutes_hidden_debt_and_ignores_prose() {
    let dir = tempfile::tempdir().unwrap();
    let mut value = serde_json::to_value(report(vec![
        inline_cell(),
        arm(Lane::Separate, 30, Some(50_000), 20, 100),
    ]))
    .unwrap();
    value["note"] = Value::String("audited_through equals final_head".into());
    let path = write_report(&dir, &value);
    let output = run_with_limits(&path);
    assert_eq!(output.status.code(), Some(3));
    let verdict: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(verdict["status"], "refuted");
    assert_eq!(verdict["disposition"], "keep_incumbent");
    assert_eq!(verdict["pairs"][0]["separate"]["debt"], 20);
}

#[test]
fn cli_explains_missing_runner_fields() {
    let dir = tempfile::tempdir().unwrap();
    let missing_config = dir.path().join("missing-config.json");
    let raw = br#"{"schema":"qoredb-audit-study/v1","claim":"none","ok":true,"cells":[]}"#;
    fs::write(&missing_config, raw).unwrap();
    let output = run_with_limits(missing_config.to_str().unwrap());
    assert_eq!(output.status.code(), Some(1));
    let verdict: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(verdict["status"], "malformed");
    assert!(verdict["error"].as_str().unwrap().contains("config"));

    let mut value = serde_json::to_value(report(vec![inline_cell(), separate_cell()])).unwrap();
    value["cells"][0].as_object_mut().unwrap().remove("p99_ns");
    let path = write_report(&dir, &value);
    let output = run_with_limits(&path);
    assert_eq!(output.status.code(), Some(1));
    let verdict: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(verdict["error"].as_str().unwrap().contains("p99_ns"));
}

#[test]
fn cli_requires_limits_and_valid_values() {
    let output = run_cli(&[]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("missing REPORT"));
    let output = run_cli(&["report.json", "--max-unverified", "eight"]);
    assert_eq!(output.status.code(), Some(2));
}
