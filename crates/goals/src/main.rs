use std::collections::BTreeMap;
use std::process::ExitCode;

use bench_frames::pool::code::packing;
use qoredb_goals::{
    Archive, ArchiveEntry, Evidence, GoalError, Nomination, Profile, TaskKey, evaluate,
    qoredb_gate, qoredb_policy, research_profile, retrieval_memory, run_round, seed,
};
use records::{open_existing_archive, print_json, read_bytes, read_json, required};
use usage::USAGE;

mod bench_domains;
mod bench_frames;
mod bench_maintenance;
mod bench_partition;
pub(crate) mod bench_server;
mod check_store;
mod converge_cli;
mod design_cli;
mod order_check;
mod performance;
mod records;
mod registry_cli;
mod rehearsal_cli;
mod release_cli;
mod replay_cli;
mod screen_receipt;
mod usage;

struct Cli {
    command: String,
    flags: BTreeMap<String, String>,
    json: bool,
}

fn main() -> ExitCode {
    let cli = match parse_args() {
        Ok(Some(cli)) => cli,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("qoredb-goals: {message}");
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match execute(cli) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("qoredb-goals: {error}");
            ExitCode::from(1)
        }
    }
}

fn parse_args() -> Result<Option<Cli>, String> {
    let mut command = None;
    let mut flags = BTreeMap::new();
    let mut json = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            return Ok(None);
        }
        if arg == "--json" {
            json = true;
            continue;
        }
        if let Some(name) = arg.strip_prefix("--") {
            let value = args
                .next()
                .ok_or_else(|| format!("--{name} requires a value"))?;
            if value.starts_with("--") {
                return Err(format!("--{name} requires a value"));
            }
            if flags.insert(name.to_string(), value).is_some() {
                return Err(format!("--{name} was supplied more than once"));
            }
            continue;
        }
        match command {
            None => command = Some(arg),
            Some(_) => return Err(format!("unexpected argument {arg}")),
        }
    }
    let command = command.ok_or("no command supplied")?;
    Ok(Some(Cli {
        command,
        flags,
        json,
    }))
}

fn execute(cli: Cli) -> Result<ExitCode, qoredb_goals::GoalError> {
    let allowed: &[&str] = match cli.command.as_str() {
        "assess" => &["evidence", "profile", "screen"],
        "record-rehearsal" => &["evidence-dir", "archive"],
        "record-design" => &["decision", "plan", "evidence", "archive"],
        command if registry_cli::flags(command).is_some() => {
            registry_cli::flags(command).unwrap_or_default()
        }
        "synthesize" => &["target", "channels"],
        "envelope" | "release-space" | "repair-space" | "read-space" => &["plan"],
        "prefix-space" | "gate-space" | "splice-space" => &["plan"],
        "field-space" | "edge-space" | "select-space" | "weave-space" => &["plan"],
        "frontier-space" => &["plan", "out"],
        command if converge_cli::flags(command).is_some() => {
            converge_cli::flags(command).unwrap_or_default()
        }
        "check-store" => &["bin", "work", "plan", "against", "history"],
        "bench-server" => &[
            "bin",
            "work",
            "clients",
            "operations",
            "payload-bytes",
            "group-size",
            "against",
        ],
        "check-performance" => &["control", "bin", "work", "plan"],
        command if order_check::handles(command) => order_check::flags(command),
        "bench-frames" => bench_frames::FLAGS,
        "bench-cache" => bench_frames::cache::FLAGS,
        "bench-repair" => bench_frames::repair::FLAGS,
        "bench-pool" | "bench-layout" | "bench-code" => bench_frames::pool::FLAGS,
        command if packing::handles(command) => packing::flags(&cli),
        "bench-partition" => &[
            "bin",
            "work",
            "operations",
            "payload-bytes",
            "repetitions",
            "partition-rows",
            "hot-rows",
            "partition-ms",
            "tier-work",
            "tier-ms",
        ],
        "bench-maintenance" => bench_maintenance::FLAGS,
        "bench-backfill" => bench_maintenance::backfill::FLAGS,
        "bench-handoff" => bench_maintenance::backfill::HANDOFF_FLAGS,
        "verify-handoff-cost" | "verify-handoff-reuse" => &["report", "sha256"],
        "verify-backfill" | "verify-handoff" => &["work", "sha256"],
        "progress" => &["history", "record"],
        "seed" => &["archive", "evidence", "profile"],
        "round" => &[
            "archive",
            "nomination",
            "incumbent",
            "challenger",
            "profile",
        ],
        "verify-replay" => &["reference", "answers", "context", "out"],
        "history" | "designs" => &["archive", "task", "failure-family"],
        "memory" => &["archive", "task", "failure-family", "limit"],
        "gate" | "profile" => &["profile"],
        command => bench_domains::flags(command).unwrap_or(&[]),
    };
    for flag in cli.flags.keys() {
        if !allowed.contains(&flag.as_str()) {
            return Err(GoalError::Invalid(format!("unexpected flag --{flag}")));
        }
    }
    match cli.command.as_str() {
        "assess" => assess(&cli),
        "record-rehearsal" => rehearsal_cli::record(&cli),
        "record-design" => design_cli::record(&cli),
        command if registry_cli::flags(command).is_some() => registry_cli::run(&cli),
        "designs" => design_cli::list(&cli),
        "synthesize" => design_cli::synthesize(&cli),
        "release-space" => design_cli::release_space(&cli),
        "envelope" => design_cli::envelope(&cli),
        "repair-space" => design_cli::repair_space(&cli),
        "read-space" => design_cli::read_space(&cli),
        "prefix-space" => design_cli::prefix_space(&cli),
        "gate-space" => design_cli::gate_space(&cli),
        "splice-space" => design_cli::splice_space(&cli),
        "field-space" => design_cli::field_space(&cli),
        "edge-space" => design_cli::edge_space(&cli),
        "select-space" => design_cli::select_space(&cli),
        "weave-space" => design_cli::weave_space(&cli),
        "frontier-space" => design_cli::frontier_space(&cli),
        command if converge_cli::flags(command).is_some() => converge_cli::run(&cli),
        "check-store" => check_store::run(&cli),
        "bench-server" => bench_server::run(&cli),
        command if bench_domains::flags(command).is_some() => bench_domains::run(&cli),
        "bench-maintenance" => bench_maintenance::run(&cli),
        "verify-handoff-cost" | "verify-handoff-reuse" => bench_maintenance::verify_cost(&cli),
        "bench-backfill" | "bench-handoff" => bench_maintenance::backfill::run(&cli),
        "verify-backfill" | "verify-handoff" => bench_maintenance::backfill::verify(&cli),
        "bench-partition" => bench_partition::run(&cli),
        "bench-frames" => bench_frames::run(&cli),
        "bench-cache" => bench_frames::cache::run(&cli),
        "bench-repair" => bench_frames::repair::run(&cli),
        "bench-pool" => bench_frames::pool::run(&cli),
        "bench-layout" => bench_frames::pool::layout::run(&cli),
        "bench-code" => bench_frames::pool::code::run(&cli),
        command if packing::handles(command) => packing::run(&cli),
        "check-performance" => performance::run(&cli),
        command if order_check::handles(command) => order_check::run(&cli),
        "progress" => check_store::dashboard::run(&cli),
        "seed" => seed_command(&cli),
        "round" => round_command(&cli),
        "verify-replay" => replay_cli::verify_replay_command(&cli),
        "history" => history(&cli),
        "memory" => memory(&cli),
        "gate" => gate_command(&cli),
        "profile" => {
            print_json(&profile(&cli)?)?;
            Ok(ExitCode::SUCCESS)
        }
        other => Err(qoredb_goals::GoalError::Invalid(format!(
            "unknown command {other}; try --help"
        ))),
    }
}

fn assess(cli: &Cli) -> Result<ExitCode, qoredb_goals::GoalError> {
    if let Some(path) = cli.flags.get("screen") {
        if cli.flags.contains_key("profile") || cli.flags.contains_key("evidence") {
            return Err(GoalError::Invalid(
                "--screen cannot be combined with --profile or --evidence".into(),
            ));
        }
        let receipt = screen_receipt::assess(&read_bytes(path)?)?;
        if cli.json {
            print_json(&receipt)?;
        } else {
            println!(
                "{}: Refuted ({}, {} logical bytes; the screen cannot qualify the product)",
                receipt.gate, receipt.reason, receipt.logical_payload_bytes
            );
        }
        return Ok(ExitCode::from(3));
    }
    let evidence: Evidence = read_json(required(cli, "evidence")?)?;
    let assessment = evaluate(&profile(cli)?.gate, &evidence)?;
    if cli.json {
        print_json(&assessment)?;
    } else {
        println!(
            "gate {} evidence {}: {:?} ({} checks: {} eligible, {} missing, {} refuted)",
            assessment.gate,
            assessment.evidence_run,
            assessment.outcome,
            assessment.checks.len(),
            assessment.eligible,
            assessment.missing,
            assessment.refuted
        );
        print_failures(&assessment);
    }
    Ok(if assessment.eligible_for_review() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

fn seed_command(cli: &Cli) -> Result<ExitCode, qoredb_goals::GoalError> {
    let archive_path = required(cli, "archive")?;
    let evidence: Evidence = read_json(required(cli, "evidence")?)?;
    let profile = profile(cli)?;
    let mut archive = Archive::open_or_init(archive_path)?;
    let run = seed(&mut archive, &profile.gate, evidence)?;
    if cli.json {
        print_json(&run)?;
    } else {
        println!(
            "seeded champion {} for {} (assessment {:?})",
            run.run_id,
            run.task.slug(),
            run.assessment.outcome
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn round_command(cli: &Cli) -> Result<ExitCode, qoredb_goals::GoalError> {
    let archive_path = required(cli, "archive")?;
    let nomination: Nomination = read_json(required(cli, "nomination")?)?;
    let incumbent: Evidence = read_json(required(cli, "incumbent")?)?;
    let challenger: Evidence = read_json(required(cli, "challenger")?)?;
    let profile = profile(cli)?;
    let mut archive = Archive::open(archive_path)?;
    let run = run_round(
        &mut archive,
        &profile.gate,
        &profile.policy,
        nomination,
        incumbent,
        challenger,
    )?;
    if cli.json {
        print_json(&run)?;
    } else {
        println!(
            "round {} for {}: {}",
            run.run_id,
            run.task.slug(),
            if run.decision.promoted {
                "PROMOTED"
            } else {
                "KEPT INCUMBENT"
            }
        );
        for reason in &run.decision.reasons {
            println!("  - {reason}");
        }
        if let (Some(before), Some(after), Some(gain)) = (
            run.comparison.incumbent_score,
            run.comparison.challenger_score,
            run.comparison.holdout_gain,
        ) {
            println!(
                "  holdout {}: {before:.6} -> {after:.6} (improvement {gain:.6})",
                run.comparison.holdout_metric
            );
        }
        if run.decision.promoted {
            println!("  champion is now {}", run.run_id);
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn history(cli: &Cli) -> Result<ExitCode, qoredb_goals::GoalError> {
    let archive = open_existing_archive(cli)?;
    let task_filter = cli.flags.get("task");
    let family_filter = cli.flags.get("failure-family");
    let entries: Vec<ArchiveEntry> = archive
        .entries()?
        .into_iter()
        .filter(|entry| {
            task_filter.is_none_or(|task| &entry.task().task == task)
                && family_filter.is_none_or(|family| &entry.task().failure_family == family)
        })
        .collect();
    let rows: Vec<HistoryRow> = entries.iter().map(HistoryRow::from_entry).collect();
    if cli.json {
        print_json(&rows)?;
    } else if rows.is_empty() {
        println!("no runs");
    } else {
        for row in &rows {
            println!(
                "{:06}  {:<8}  {:<40}  {}__{}  {}",
                row.sequence,
                row.status,
                row.run_id,
                row.task,
                row.failure_family,
                row.gate.as_deref().unwrap_or("observation")
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[derive(serde::Serialize)]
struct HistoryRow {
    #[serde(skip_serializing_if = "Option::is_none")]
    gate: Option<String>,
    sequence: u64,
    kind: String,
    run_id: String,
    task: String,
    failure_family: String,
    status: String,
    promoted: Option<bool>,
    holdout_metric: Option<String>,
    incumbent_score: Option<f64>,
    challenger_score: Option<f64>,
}

impl HistoryRow {
    fn from_entry(entry: &ArchiveEntry) -> Self {
        match entry {
            ArchiveEntry::Seed(run) => Self {
                gate: Some(run.gate_id.clone()),
                sequence: run.sequence,
                kind: "seed".into(),
                run_id: run.run_id.clone(),
                task: run.task.task.clone(),
                failure_family: run.task.failure_family.clone(),
                status: "seed".into(),
                promoted: None,
                holdout_metric: None,
                incumbent_score: None,
                challenger_score: None,
            },
            ArchiveEntry::Round(run) => Self {
                gate: Some(run.gate_id.clone()),
                sequence: run.sequence,
                kind: "round".into(),
                run_id: run.run_id.clone(),
                task: run.task.task.clone(),
                failure_family: run.task.failure_family.clone(),
                status: if run.decision.promoted {
                    "promoted".into()
                } else {
                    "kept".into()
                },
                promoted: Some(run.decision.promoted),
                holdout_metric: Some(run.comparison.holdout_metric.clone()),
                incumbent_score: run.comparison.incumbent_score,
                challenger_score: run.comparison.challenger_score,
            },
            ArchiveEntry::Observation(run) => Self {
                gate: None,
                sequence: run.sequence,
                kind: "observation".into(),
                run_id: run.run_id.clone(),
                task: run.observation.task.task.clone(),
                failure_family: run.observation.task.failure_family.clone(),
                status: if run.observation.blockers.is_empty() {
                    "checked".into()
                } else {
                    "blocked".into()
                },
                promoted: None,
                holdout_metric: None,
                incumbent_score: None,
                challenger_score: None,
            },
        }
    }
}

fn gate_command(cli: &Cli) -> Result<ExitCode, qoredb_goals::GoalError> {
    let gate = profile(cli)?.gate;
    if cli.json {
        print_json(&gate)?;
    } else {
        println!(
            "{} ({} mandatory checks)",
            gate.id(),
            gate.checks.iter().filter(|check| check.mandatory).count()
        );
        for check in &gate.checks {
            println!("  [{}] {}: {}", check.id, check.title, check.rule.label());
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn profile(cli: &Cli) -> Result<Profile, GoalError> {
    let Some(value) = cli.flags.get("profile") else {
        return Ok(Profile {
            gate: qoredb_gate(),
            policy: qoredb_policy(),
        });
    };
    let profile = if value == "research" {
        research_profile()
    } else {
        read_json(value)?
    };
    profile.validate_research()?;
    Ok(profile)
}

fn memory(cli: &Cli) -> Result<ExitCode, GoalError> {
    let archive = open_existing_archive(cli)?;
    let task = TaskKey::new(required(cli, "task")?, required(cli, "failure-family")?);
    let limit = cli.flags.get("limit").map_or(Ok(10), |value| {
        value
            .parse::<usize>()
            .map_err(|_| GoalError::Invalid("invalid memory limit".into()))
    })?;
    let advice = retrieval_memory(&archive, &task, limit)?;
    if cli.json {
        print_json(&advice)?;
    } else {
        println!(
            "advisory retrieval memory for {} (not a promotion verdict)",
            task.slug()
        );
        for row in advice {
            println!(
                "  {}: {:.3} ({} of {} matched rounds promoted) [{}]",
                row.strategy,
                row.utility,
                row.promoted,
                row.compared,
                row.recent_runs.join(", ")
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn print_failures(assessment: &qoredb_goals::Assessment) {
    for check in assessment.failures() {
        println!("  {:?} {}: {}", check.status, check.id, check.detail);
    }
}
