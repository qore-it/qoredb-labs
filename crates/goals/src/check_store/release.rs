//! Release-track summary for one ordinary store regression report.

mod guard;

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) fn fixture(sha: &str, bytes: usize) -> Vec<u8> {
    let mut report = tests::valid_report();
    report["binary"]["sha256"] = serde_json::json!(sha);
    report["binary"]["bytes"] = serde_json::json!(bytes);
    serde_json::to_vec(&report).unwrap()
}

use qoredb_goals::GoalError;
use qoredb_goals::canonical::sha256_hex;
use serde::Serialize;
use serde_json::Value;

use super::plan;
use super::progress::{self, Baseline};
use super::report::{self, REPORT_SCHEMA};

const SUMMARY_SCHEMA: &str = "qoredb-goals/check-store-release/v1";
const MAX_REPORT_BYTES: u64 = 4 * 1024 * 1024;
const BUILTIN_LOGICAL_BYTES: u64 = 399;
const BACKUP_CHECKS: [&str; 5] = [
    "backup",
    "verify",
    "restore",
    "audit.restored",
    "search.restored",
];

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("check-store release summary: {why}"))
}

#[derive(Serialize)]
struct Summary {
    schema: &'static str,
    status: String,
    passed: bool,
    checks: u64,
    checks_passed: u64,
    checks_failed: u64,
    checks_unchecked: u64,
    plan_sha256: String,
    plan_bytes: u64,
    smoke_payload_bytes: u64,
    report_sha256: String,
    candidate_sha256: String,
    candidate_bytes: u64,
    qualification: &'static str,
    nonqualifying: bool,
    tb_evidence: bool,
    durability_evidence: bool,
    production_evidence: bool,
    scope: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    diagnostics: Option<Diagnostics>,
}

#[derive(Serialize)]
struct Diagnostics {
    message: &'static str,
    failed_checks: Vec<String>,
    unchecked_checks: Vec<String>,
    failures: Vec<String>,
}

fn expected_coverage(plan: &plan::Plan) -> report::Coverage {
    let artifact = report::Artifact {
        path: "built-in".into(),
        sha256: String::new(),
        bytes: 0,
    };
    let mut session = report::Session::new(artifact.clone(), artifact, String::new(), false);
    report::record_coverage(&mut session, plan);
    session.coverage
}

fn validate_evidence(
    report: &guard::Report,
    branch: Option<&guard::BranchInventory>,
    builtin: &plan::Plan,
) -> Result<u64, GoalError> {
    let measured = &report.measured;
    if measured.command_count == 0
        || measured.measured_ms_max > measured.measured_ms_total
        || measured.measured_ms_max > measured.wall_ms
    {
        return Err(invalid("measured command timing counters disagree"));
    }
    let passed = report.passed();
    let smoke = measured
        .store_logical_bytes
        .ok_or_else(|| invalid("report has no observed logical payload bytes"))?;
    if smoke == 0 || smoke > BUILTIN_LOGICAL_BYTES || (passed && smoke != BUILTIN_LOGICAL_BYTES) {
        return Err(invalid(
            "smoke payload bytes are outside the local fixture bound",
        ));
    }
    for (name, bytes) in [
        ("store physical bytes", measured.store_physical_bytes),
        ("stored frame bytes", measured.stored_frame_bytes),
        ("backup physical bytes", measured.backup_physical_bytes),
    ] {
        if bytes == Some(0) {
            return Err(invalid(&format!("{name} are zero")));
        }
    }
    if passed {
        if measured.store_physical_bytes.is_none()
            || measured.stored_frame_bytes.is_none()
            || measured.prefix_before_index_bytes.is_none()
            || measured.prefix_after_index_bytes.is_none()
            || measured.backup_physical_bytes.is_none()
        {
            return Err(invalid(
                "passing report lacks required measured store evidence",
            ));
        }
        report.validate_probes(builtin)?;
    }
    let backup_passed = BACKUP_CHECKS
        .iter()
        .all(|id| report.check_status(id) == Some("pass"));
    match measured.backup_physical_bytes {
        Some(backup) => {
            if !backup_passed {
                return Err(invalid(
                    "advertised backup/restore evidence disagrees with its checks",
                ));
            }
            let physical = measured
                .store_physical_bytes
                .ok_or_else(|| invalid("backup evidence lacks store physical bytes"))?;
            if physical != backup {
                return Err(invalid("backup and store physical bytes disagree"));
            }
        }
        None => {
            if backup_passed {
                return Err(invalid(
                    "backup/restore checks passed without advertised evidence",
                ));
            }
        }
    }
    if let Some(branch) = branch {
        if branch.store_id.len() != 16 {
            return Err(invalid("branch inventory store id is malformed"));
        }
        if branch.logical_payload_bytes != smoke
            || measured.stored_frame_bytes != Some(branch.stored_frame_bytes)
            || branch.stored_frame_bytes == 0
            || branch.events == 0
            || branch.main_head == 0
            || branch.named_branches == 0
            || branch.branch_transactions == 0
            || branch.branch_decisions == 0
        {
            return Err(invalid(
                "branch inventory disagrees with measured store evidence",
            ));
        }
    } else if passed {
        return Err(invalid("passing report lacks branch inventory evidence"));
    }
    Ok(smoke)
}

/// Summarize one saved ordinary `check-store` report for a release candidate.
pub(crate) fn summary(
    candidate_sha256: &str,
    candidate_bytes: u64,
    raw: &[u8],
) -> Result<Value, GoalError> {
    if !qoredb_goals::canonical::is_sha256(candidate_sha256) {
        return Err(invalid("candidate SHA-256 is malformed"));
    }
    if candidate_bytes == 0 {
        return Err(invalid("candidate size is zero"));
    }

    let report = guard::Report::parse(raw)?;
    let expected = progress::inventory(REPORT_SCHEMA)?;
    report.validate_inventory(&expected)?;

    let builtin = plan::parse(plan::BUILTIN)
        .map_err(|error| invalid(&format!("built-in plan is invalid: {error}")))?;
    let plan_sha = sha256_hex(plan::BUILTIN);
    let plan_bytes = plan::BUILTIN.len() as u64;
    if report.plan.path != "built-in"
        || report.plan.sha256 != plan_sha
        || report.plan.bytes != plan_bytes
    {
        return Err(invalid("report plan is not the pinned built-in plan"));
    }
    if report.binary.sha256 != candidate_sha256 || report.binary.bytes != candidate_bytes {
        return Err(invalid(
            "report binary artifact does not match the candidate",
        ));
    }

    let baseline = Baseline::parse(raw, &plan_sha)?;
    if baseline.binary != candidate_sha256 || baseline.digest != sha256_hex(raw) {
        return Err(invalid("baseline binding disagrees with the saved report"));
    }
    if baseline.outcomes.len() != report.checks.len() {
        return Err(invalid("baseline check outcomes are incomplete"));
    }
    for row in &report.checks {
        if baseline.outcomes.get(&row.id).map(String::as_str) != Some(row.status.as_str()) {
            return Err(invalid(
                "baseline check outcomes disagree with the report rows",
            ));
        }
    }

    super::dashboard::validate_report(raw)?;

    if !report.coverage.matches(&expected_coverage(&builtin)) {
        return Err(invalid("coverage does not match the pinned built-in plan"));
    }
    let branch = report.parse_branch_inventory()?;
    let smoke = validate_evidence(&report, branch.as_ref(), &builtin)?;

    let passed = report.passed();
    let diagnostics = (!passed).then(|| Diagnostics {
        message: "completed regression did not pass every check; this is not qualification evidence",
        failed_checks: report
            .checks
            .iter()
            .filter(|row| row.status == "fail")
            .map(|row| row.id.clone())
            .collect(),
        unchecked_checks: report
            .checks
            .iter()
            .filter(|row| row.status == "unchecked")
            .map(|row| row.id.clone())
            .collect(),
        failures: report.failures.clone(),
    });
    let out = Summary {
        schema: SUMMARY_SCHEMA,
        status: report.status.clone(),
        passed,
        checks: report.counts.total,
        checks_passed: report.counts.passed,
        checks_failed: report.counts.failed,
        checks_unchecked: report.counts.unchecked,
        plan_sha256: plan_sha,
        plan_bytes,
        smoke_payload_bytes: smoke,
        report_sha256: baseline.digest,
        candidate_sha256: candidate_sha256.to_string(),
        candidate_bytes,
        qualification: "none",
        nonqualifying: true,
        tb_evidence: false,
        durability_evidence: false,
        production_evidence: false,
        scope: "ordinary local store regression only; never multi-PB, TB, durability, production or qualification evidence",
        diagnostics,
    };
    Ok(serde_json::to_value(out)?)
}
