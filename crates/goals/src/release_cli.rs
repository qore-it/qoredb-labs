//! Local, non-publishing release preparation and replay.
use crate::{Cli, print_json, required};
use qoredb_goals::{
    AssessmentOutcome, Evidence, GoalError,
    canonical::{is_sha256, sha256_hex},
    release::{self, Candidate, Drill, PROFILE, Plan},
};
use serde_json::{Value, json};
use std::{path::Path, process::ExitCode};

mod bundle;
mod files;
pub(crate) use files::read as read_input;

type Result<T> = std::result::Result<T, GoalError>;

fn invalid(reason: impl Into<String>) -> GoalError {
    GoalError::Invalid(reason.into())
}
fn require(ok: bool, reason: &str) -> Result<()> {
    if ok { Ok(()) } else { Err(invalid(reason)) }
}

fn plan_bytes(cli: &Cli) -> Result<Vec<u8>> {
    match cli.flags.get("plan") {
        Some(name) => files::read(Path::new(name), 65536),
        None => Ok(release::DEFAULT.to_vec()),
    }
}

fn describe(cli: &Cli) -> Result<ExitCode> {
    let raw = plan_bytes(cli)?;
    let plan = Plan::parse(&raw)?;
    let mut result = plan.describe()?;
    result["plan_sha256"] = json!(sha256_hex(&raw));
    if cli.json {
        print_json(&result)?;
    } else {
        println!(
            "{PROFILE} · {} · {} retained logical bytes",
            plan.name(),
            plan.target_logical_bytes
        );
        println!(
            "{}% free reserve; planning estimates only, before maintenance scratch:",
            plan.reserve_percent
        );
        for row in result["sizing_scenarios_not_evidence"]
            .as_array()
            .expect("sizing scenarios")
        {
            println!(
                "  {}x physical/logical: {} B for live + offline backup + restore, including reserve",
                row["physical_to_logical"], row["provisioned_before_scratch_bytes"]
            );
        }
        println!(
            "Operating limits: {}",
            if plan.limits.is_some() {
                "configured"
            } else {
                "not set; review blocked"
            }
        );
        println!("Plan SHA-256: {}", sha256_hex(&raw));
        println!("Single-node release planning only. No qualification or deployment.");
    }
    Ok(ExitCode::SUCCESS)
}

fn stage(cli: &Cli) -> Result<ExitCode> {
    let plan = plan_bytes(cli)?;
    let spec = Plan::parse(&plan)?;
    let out = Path::new(required(cli, "out")?);
    let package = bundle::stage(cli, plan, out)?;
    let ready = package.candidate.store_passed && package.candidate.performance_passed;
    let result = json!({"schema":"qoredb-goals/stage-release/v2","profile":PROFILE,
        "status":if ready{"staged"}else{"regression_failed"},"candidate":spec.name(),
        "target_logical_bytes":spec.target_logical_bytes,"manifest_sha256":package.candidate.manifest_sha256,
        "binary_sha256":package.candidate.binary_sha256,"binary_bytes":package.binary_bytes,
        "binary_included":package.binary_included,"source_sha256":package.source_sha256,"source":package.source,
        "source_name":package.source_name,"plan_sha256":package.candidate.plan_sha256,
        "revision":package.revision,"bundle":out,"store":package.store,"performance":package.performance,
        "limits_configured":spec.limits.is_some(),"qualification_evidence":false,
        "production_approved":false,"deployment_authorized":false});
    if cli.json {
        print_json(&result)?;
    } else {
        println!(
            "{}: {} at {}",
            spec.name(),
            if ready {
                "staged for testing"
            } else {
                "regression failed"
            },
            out.display()
        );
        println!(
            "Manifest SHA-256 (retain separately): {}",
            package.candidate.manifest_sha256
        );
        println!("Evidence-only packet; no executable included.");
        println!("Not approved for production. Run verify-release with this pin.");
    }
    Ok(if ready {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

fn drill(dir: &str) -> Result<Drill> {
    let root = Path::new(dir);
    files::directory(root)?;
    let mut records: [Vec<u8>; 5] = Default::default();
    for (record, file) in records.iter_mut().zip(Drill::FILES) {
        *record = files::read(&root.join(file), 65536)?;
    }
    Drill::check(records.each_ref().map(Vec::as_slice))
}

fn verify(cli: &Cli) -> Result<ExitCode> {
    let root = Path::new(required(cli, "bundle")?);
    let external = bundle::External {
        bin: cli.flags.get("bin").map(String::as_str),
        registry: cli.flags.get("registry").map(Path::new),
    };
    let packet = bundle::verify(root, required(cli, "sha256")?, external)?;
    let plan = Plan::parse(&packet.plan)?;
    let history = cli.flags.get("drill").map(|s| drill(s)).transpose()?;
    let evidence_dir = cli.flags.get("evidence").map(Path::new);
    let pin = cli.flags.get("evidence-sha256");
    let evidence: Option<Evidence> = match (evidence_dir, pin) {
        (None, None) => None,
        (Some(dir), Some(pin)) => {
            files::directory(dir)?;
            let bytes = files::read(&dir.join("evidence.json"), files::REPORT_MAX)?;
            require(
                is_sha256(pin) && sha256_hex(&bytes) == *pin,
                "field evidence digest changed",
            )?;
            Some(serde_json::from_slice(&bytes)?)
        }
        _ => return Err(invalid("supply --evidence and --evidence-sha256 together")),
    };
    let review =
        packet
            .candidate
            .review(&packet.plan, history.as_ref(), evidence.as_ref(), |name| {
                let dir = evidence_dir.ok_or_else(|| invalid("no evidence directory"))?;
                files::read(&dir.join(format!("{name}.json")), files::REPORT_MAX)
            })?;
    let ready = review.outcome == AssessmentOutcome::EligibleForReview;
    let v2 = packet.source_sha256.is_some();
    let result = if v2 {
        json!({"schema":"qoredb-goals/release-review/v2","profile":PROFILE,
            "candidate":plan.name(),"revision":packet.revision,"verified_bundle":true,
            "manifest_sha256":packet.candidate.manifest_sha256,"binary_sha256":packet.candidate.binary_sha256,
            "binary_bytes":packet.binary_bytes,"binary_included":packet.binary_included,
            "source_sha256":packet.source_sha256,"source":packet.source,"source_name":packet.source_name,
            "plan_sha256":packet.candidate.plan_sha256,"target_logical_bytes":plan.target_logical_bytes,
            "store":packet.store,"performance":packet.performance,"drill":history,"evidence_sha256":pin,
            "review":review,"eligible_for_owner_review":ready,"production_approved":false,
            "deployment_authorized":false,"qualification_evidence":false})
    } else {
        json!({"schema":"qoredb-goals/release-review/v1","profile":PROFILE,
            "candidate":plan.name(),"revision":packet.revision,"verified_bundle":true,
            "manifest_sha256":packet.candidate.manifest_sha256,"binary_sha256":packet.candidate.binary_sha256,
            "plan_sha256":packet.candidate.plan_sha256,"target_logical_bytes":plan.target_logical_bytes,
            "store":packet.store,"performance":packet.performance,"drill":history,"evidence_sha256":pin,
            "review":review,"eligible_for_owner_review":ready,"production_approved":false,
            "deployment_authorized":false,"qualification_evidence":false})
    };
    if cli.json {
        print_json(&result)?;
    } else {
        if v2 {
            println!(
                "{}: evidence-only bundle verified · {:?}",
                plan.name(),
                review.outcome
            );
            println!(
                "External binary: {} shasum · {} bytes, not included in packet",
                packet.candidate.binary_sha256, packet.binary_bytes
            );
        } else {
            println!("{}: bundle verified · {:?}", plan.name(), review.outcome);
        }
        println!(
            "Main history: {} / {} logical bytes",
            history.as_ref().map_or(0, |d| d.logical_payload_bytes),
            plan.target_logical_bytes
        );
        if let Some(d) = history {
            println!("Drill SHA-256: {}", d.drill_sha256);
        }
        for blocker in review.blockers {
            println!("  - {blocker}");
        }
        println!("Owner approval required. Nothing published or deployed.");
    }
    Ok(if ready {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

pub(super) fn run(cli: &Cli) -> Result<ExitCode> {
    match cli.command.as_str() {
        "release-plan" => describe(cli),
        "stage-release" => stage(cli),
        "verify-release" => verify(cli),
        _ => Err(invalid("unknown release operation")),
    }
}
