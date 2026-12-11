use std::fs;
use std::process::ExitCode;

use qoredb_goals::replay::verify_replay;
use qoredb_goals::{Evidence, GoalError, ReplayReport};
use serde::Serialize;

use crate::{Cli, print_json, read_bytes, required};

#[derive(Serialize)]
struct VerificationOutput<'a> {
    report: &'a ReplayReport,
    evidence: &'a Evidence,
}

pub fn verify_replay_command(cli: &Cli) -> Result<ExitCode, GoalError> {
    let reference = read_bytes(required(cli, "reference")?)?;
    let answers = read_bytes(required(cli, "answers")?)?;
    let context = read_bytes(required(cli, "context")?)?;
    let verification = verify_replay(&reference, &answers, &context)?;

    if let Some(path) = cli.flags.get("out") {
        fs::write(path, serde_json::to_vec_pretty(&verification.evidence)?)?;
    }

    let report = &verification.report;
    if cli.json {
        print_json(&VerificationOutput {
            report,
            evidence: &verification.evidence,
        })?;
    } else if let Some(path) = cli.flags.get("out") {
        println!(
            "verified {} cases for {}: {} accepted, {} rejected, {} missing; wrote {path}",
            report.case_count,
            report.task.slug(),
            report.accepted,
            report.rejected,
            report.missing_answers
        );
        println!(
            "oracle {} answers {} context {} candidate {}",
            report.oracle_digest,
            report.answers_digest,
            report.context_digest,
            report.candidate_digest
        );
        println!(
            "snapshot {} ordered cases {}",
            report.snapshot_digest, report.cases_digest
        );
    } else {
        print_json(&verification.evidence)?;
        eprintln!(
            "verified {} cases: {} accepted, {} rejected, {} missing; oracle {} answers {} context {}",
            report.case_count,
            report.accepted,
            report.rejected,
            report.missing_answers,
            report.oracle_digest,
            report.answers_digest,
            report.context_digest
        );
    }
    Ok(ExitCode::SUCCESS)
}
