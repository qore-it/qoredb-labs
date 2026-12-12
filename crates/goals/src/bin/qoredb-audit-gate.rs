//! Compare one matched audit study without executing an engine workload.
//!
//! The gate guards against lowering reported p99 latency by doing less
//! foreground work or leaving verification debt behind.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod audit_gate;

use audit_gate::types::{Limits, StudyReport};
use audit_gate::{Decision, evaluate};

const MAX_REPORT_BYTES: u64 = 8 * 1024 * 1024;

const USAGE: &str = "\
qoredb-audit-gate — matched audit-study comparator for deferred verification

Usage:
  qoredb-audit-gate REPORT --max-unverified N --min-p99-gain-permille N
      [--max-peak-growth N] [--debt-tolerance N] [--max-sampled-debt-age-ms N]
      [--json]

REPORT is one qoredb-audit-study/v1 JSON report. The gate compares the inline
verification arm (baseline) with the separate audit lane (candidate) for every
recovery mode, repeat and input digest.

Limits:
  --max-unverified N          per-cell debt bound (final_head - audited_through)
  --min-p99-gain-permille N   required paired p99 improvement in per mille
  --max-peak-growth N         peak audit-lag growth beyond initial_transactions
                              (default 128)
  --debt-tolerance N          candidate debt may exceed inline debt by at most N
                               (default 0)
  --max-sampled-debt-age-ms N  require windowed age samples in both arms and
                               bound the largest sampled age in milliseconds

Exit codes: 0 substantive_improvement; 3 refuted, inconclusive or blocked;
            1 malformed report or missing runner fields; 2 usage error.

The verdict is scoped to the declared evidence only. It does not qualify the
multi-PB baseline, adopt a production gate, or grant adoption authority.
";

struct Args {
    report: PathBuf,
    limits: Limits,
}

fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(Some(args)) => args,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("qoredb-audit-gate: {message}");
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    run(&args)
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut report = None;
    let mut max_unverified = None;
    let mut min_gain = None;
    let mut max_peak_growth = None;
    let mut debt_tolerance = None;
    let mut max_sampled_debt_age_ms = None;

    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            return Ok(None);
        }
        if arg == "--json" {
            continue;
        }
        if let Some(name) = arg.strip_prefix("--") {
            let value = args
                .next()
                .ok_or_else(|| format!("--{name} requires a value"))?;
            if value.starts_with("--") {
                return Err(format!("--{name} requires a value"));
            }
            match name {
                "max-unverified" => set_value(&mut max_unverified, name, &value)?,
                "min-p99-gain-permille" => set_value(&mut min_gain, name, &value)?,
                "max-peak-growth" => set_value(&mut max_peak_growth, name, &value)?,
                "debt-tolerance" => set_value(&mut debt_tolerance, name, &value)?,
                "max-sampled-debt-age-ms" => set_value(&mut max_sampled_debt_age_ms, name, &value)?,
                other => return Err(format!("unexpected flag --{other}")),
            }
            continue;
        }
        if report.replace(PathBuf::from(&arg)).is_some() {
            return Err(format!("unexpected argument {arg}"));
        }
    }

    let report = report.ok_or("missing REPORT path")?;
    let max_unverified = max_unverified.ok_or("missing required --max-unverified")?;
    let min_p99_gain_permille = min_gain.ok_or("missing required --min-p99-gain-permille")?;
    Ok(Some(Args {
        report,
        limits: Limits {
            max_unverified,
            min_p99_gain_permille,
            max_peak_growth: max_peak_growth.unwrap_or(audit_gate::DEFAULT_MAX_PEAK_GROWTH),
            debt_tolerance: debt_tolerance.unwrap_or(0),
            max_sampled_debt_age_ms,
        },
    }))
}

fn set_value(slot: &mut Option<u64>, name: &str, value: &str) -> Result<(), String> {
    let parsed = value.parse::<u64>().map_err(|_| {
        format!("invalid --{name} value {value:?} (expected a non-negative integer)")
    })?;
    if slot.replace(parsed).is_some() {
        return Err(format!("--{name} supplied more than once"));
    }
    Ok(())
}

fn run(args: &Args) -> ExitCode {
    let bytes = match read_report(&args.report) {
        Ok(bytes) => bytes,
        Err(error) => {
            return malformed(
                &format!("cannot read {}: {error}", args.report.display()),
                "",
            );
        }
    };
    let report_digest = audit_gate::digest::sha256_hex(&bytes);
    let study: StudyReport = match serde_json::from_slice(&bytes) {
        Ok(study) => study,
        Err(error) => {
            return malformed(&format!("invalid report JSON: {error}"), &report_digest);
        }
    };
    match evaluate(study, args.limits, report_digest.clone()) {
        Ok(output) => {
            match serde_json::to_string_pretty(&output) {
                Ok(json) => println!("{json}"),
                Err(error) => {
                    return malformed(
                        &format!("cannot serialize verdict: {error}"),
                        &report_digest,
                    );
                }
            }
            exit_for(output.status)
        }
        Err(error) => malformed(&error.to_string(), &report_digest),
    }
}

fn read_report(path: &Path) -> io::Result<Vec<u8>> {
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected a regular file",
        ));
    }
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > MAX_REPORT_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected a regular file up to 8 MiB",
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_REPORT_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_REPORT_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "report exceeds 8 MiB",
        ));
    }
    Ok(bytes)
}

fn exit_for(status: Decision) -> ExitCode {
    match status {
        Decision::SubstantiveImprovement => ExitCode::SUCCESS,
        Decision::Refuted | Decision::Inconclusive => ExitCode::from(3),
    }
}

fn malformed(message: &str, report_digest: &str) -> ExitCode {
    let value = serde_json::json!({
        "schema": audit_gate::report::GATE_SCHEMA,
        "status": "malformed",
        "claim": "none",
        "report_digest": report_digest,
        "error": message,
    });
    match serde_json::to_string_pretty(&value) {
        Ok(json) => println!("{json}"),
        Err(error) => eprintln!("qoredb-audit-gate: {error}"),
    }
    ExitCode::from(1)
}
