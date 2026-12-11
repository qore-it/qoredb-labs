//! Producer, audit, context and scorer CLI for the retrieval pilot.
//!
//! It never runs a model, a reference oracle or candidate output.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use qoredb_goals::retrieval_pilot::{
    AuditReport, CaseFile, CorpusFile, DEFAULT_FAMILY, DEFAULT_K, DEFAULT_ORACLE_NAME,
    DEFAULT_ORACLE_VERSION, DEFAULT_SLOT_BYTES, DEFAULT_TASK, DEFAULT_UTILITY_WEIGHT,
    OracleAnswers, PacketManifest, PilotBuild, Split, UtilityIndex, audit_build, audit_pair,
    build_arm, context_for, outcomes_from_evidence, score_arms, utility_from_outcomes,
    validate_answers, validate_case_file, validate_corpus, validate_utility,
};
use qoredb_goals::{CandidateIdentity, Evidence, GoalError, TaskKey};
use serde::Serialize;
use serde::de::DeserializeOwned;

const USAGE: &str = "\
retrieval-pilot — frozen input-side packets for relevance vs outcome-weighted retrieval

Usage:
  retrieval-pilot packets --cases FILE --corpus FILE --answers FILE --split train|holdout
      --arm baseline|utility --run-id ID --public DIR --private DIR
      [--utility FILE] [--k N] [--slot-bytes N] [--task ID] [--failure-family ID]
      [--oracle-name ID] [--oracle-version ID]
  retrieval-pilot audit --cases FILE --corpus FILE --public DIR --private DIR
  retrieval-pilot pair --baseline-manifest FILE --utility-manifest FILE
  retrieval-pilot context --reference FILE --run-id ID --candidate-name ID
      --candidate-version ID --out FILE [--nomination-id ID] [--cost-micro-usd N]
  retrieval-pilot outcomes --manifest FILE --evidence FILE --out FILE
  retrieval-pilot utility --outcomes FILE --corpus FILE --out FILE [--weight F]
  retrieval-pilot score --baseline-manifest FILE --baseline-evidence FILE
      --utility-manifest FILE --utility-evidence FILE --out FILE [--json]
  retrieval-pilot --help

The private directory holds references (with expected answers) and manifests.
Give a responder only the public task sheet and one answer file. Use
qoredb-goals verify-replay on each private reference and its answers.
";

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
            eprintln!("retrieval-pilot: {message}");
            return ExitCode::from(2);
        }
    };
    match execute(cli) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("retrieval-pilot: {error}");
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
                return Err(format!("--{name} supplied more than once"));
            }
            continue;
        }
        if command.is_some() {
            return Err(format!("unexpected argument {arg}"));
        }
        command = Some(arg);
    }
    let command = command.ok_or("no command supplied")?;
    Ok(Some(Cli {
        command,
        flags,
        json,
    }))
}

fn execute(cli: Cli) -> Result<ExitCode, GoalError> {
    let allowed: &[&str] = match cli.command.as_str() {
        "packets" => &[
            "cases",
            "corpus",
            "answers",
            "split",
            "arm",
            "run-id",
            "public",
            "private",
            "utility",
            "k",
            "slot-bytes",
            "task",
            "failure-family",
            "oracle-name",
            "oracle-version",
        ],
        "audit" => &["cases", "corpus", "public", "private"],
        "pair" => &["baseline-manifest", "utility-manifest"],
        "context" => &[
            "reference",
            "run-id",
            "candidate-name",
            "candidate-version",
            "out",
            "nomination-id",
            "cost-micro-usd",
        ],
        "outcomes" => &["manifest", "evidence", "out"],
        "utility" => &["outcomes", "corpus", "out"],
        "score" => &[
            "baseline-manifest",
            "baseline-evidence",
            "utility-manifest",
            "utility-evidence",
            "out",
        ],
        _ => &[],
    };
    if let Some(flag) = cli
        .flags
        .keys()
        .find(|key| !allowed.contains(&key.as_str()))
    {
        return Err(GoalError::Invalid(format!("unexpected flag --{flag}")));
    }
    match cli.command.as_str() {
        "packets" => packets(&cli),
        "audit" => audit(&cli),
        "pair" => pair(&cli),
        "context" => context(&cli),
        "outcomes" => outcomes(&cli),
        "utility" => utility(&cli),
        "score" => score(&cli),
        other => Err(GoalError::Invalid(format!(
            "unknown command {other}; try --help"
        ))),
    }
}

fn packets(cli: &Cli) -> Result<ExitCode, GoalError> {
    let cases_path = required(cli, "cases")?;
    let corpus_path = required(cli, "corpus")?;
    let answers_path = required(cli, "answers")?;
    let public = PathBuf::from(required(cli, "public")?);
    let private = PathBuf::from(required(cli, "private")?);
    ensure_separate(&public, &private)?;

    let case_bytes = read_bytes(cases_path)?;
    let case_file: CaseFile = parse(&case_bytes, cases_path)?;
    validate_case_file(&case_file)?;
    let corpus_bytes = read_bytes(corpus_path)?;
    let corpus: CorpusFile = parse(&corpus_bytes, corpus_path)?;
    validate_corpus(&corpus)?;
    let answers_bytes = read_bytes(answers_path)?;
    let answers: OracleAnswers = parse(&answers_bytes, answers_path)?;
    validate_answers(&answers)?;

    let split = Split::parse(required(cli, "split")?)?;
    let arm = qoredb_goals::retrieval_pilot::Arm::parse(required(cli, "arm")?)?;
    let run_id = required(cli, "run-id")?;
    let k = parse_usize(cli, "k", DEFAULT_K)?;
    let slot_bytes = parse_usize(cli, "slot-bytes", DEFAULT_SLOT_BYTES)?;
    let task = TaskKey::new(
        cli.flags.get("task").map_or(DEFAULT_TASK, String::as_str),
        cli.flags
            .get("failure-family")
            .map_or(DEFAULT_FAMILY, String::as_str),
    );
    task.validate()?;
    let oracle = qoredb_goals::OracleIdentity {
        name: cli
            .flags
            .get("oracle-name")
            .map_or(DEFAULT_ORACLE_NAME, String::as_str)
            .to_string(),
        version: cli
            .flags
            .get("oracle-version")
            .map_or(DEFAULT_ORACLE_VERSION, String::as_str)
            .to_string(),
    };
    let utility = match cli.flags.get("utility") {
        Some(path) => {
            if arm != qoredb_goals::retrieval_pilot::Arm::Utility {
                return Err(GoalError::Invalid(
                    "--utility is only valid for --arm utility".into(),
                ));
            }
            let bytes = read_bytes(path)?;
            let index: UtilityIndex = parse(&bytes, path)?;
            validate_utility(&index)?;
            Some((index, digest(&bytes)))
        }
        None => {
            if arm == qoredb_goals::retrieval_pilot::Arm::Utility {
                return Err(GoalError::Invalid(
                    "--arm utility requires --utility".into(),
                ));
            }
            None
        }
    };
    let (utility_index, utility_digest) = match &utility {
        Some((index, digest)) => (Some(index), Some(digest.clone())),
        None => (None, None),
    };
    let build = build_arm(
        &case_file.cases,
        &corpus,
        &answers,
        split,
        arm,
        utility_index,
        run_id,
        &task,
        &oracle,
        k,
        slot_bytes,
        &digest(&answers_bytes),
        utility_digest,
    )?;
    fs::create_dir_all(&public)?;
    fs::create_dir_all(&private)?;
    write_json(&public.join("tasksheet.json"), &build.tasksheet)?;
    let reference_path = private.join("reference.json");
    if let Some(parent) = reference_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&reference_path, &build.reference)?;
    write_json(&private.join("manifest.json"), &build.manifest)?;
    write_json(&private.join("work_frame.json"), &build.work_frame)?;
    let sizes: Vec<usize> = build
        .manifest
        .budgets
        .packet_bytes_by_case
        .iter()
        .map(|row| row.input_bytes)
        .collect();
    println!(
        "{} {} packets: {} cases, packet bytes {}..{}, k {}, slot {}",
        arm.as_str(),
        split.as_str(),
        sizes.len(),
        sizes.iter().min().copied().unwrap_or(0),
        sizes.iter().max().copied().unwrap_or(0),
        k,
        slot_bytes
    );
    println!("public {}", public.join("tasksheet.json").display());
    println!("private {}", private.display());
    Ok(ExitCode::SUCCESS)
}

fn audit(cli: &Cli) -> Result<ExitCode, GoalError> {
    let public = PathBuf::from(required(cli, "public")?);
    let private = PathBuf::from(required(cli, "private")?);
    let case_bytes = read_bytes(required(cli, "cases")?)?;
    let case_file: CaseFile = parse(&case_bytes, required(cli, "cases")?)?;
    validate_case_file(&case_file)?;
    let corpus_bytes = read_bytes(required(cli, "corpus")?)?;
    let corpus: CorpusFile = parse(&corpus_bytes, required(cli, "corpus")?)?;
    validate_corpus(&corpus)?;
    let tasksheet = read_json(public.join("tasksheet.json"))?;
    let reference = read_bytes(private.join("reference.json"))?;
    let manifest = read_json(private.join("manifest.json"))?;
    let work_frame = read_json(private.join("work_frame.json"))?;
    let build = PilotBuild {
        tasksheet,
        reference,
        manifest,
        work_frame,
    };
    let report = audit_build(&build, &case_file.cases, &corpus)?;
    print_audit(&report);
    Ok(if report.passed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

fn pair(cli: &Cli) -> Result<ExitCode, GoalError> {
    let baseline: PacketManifest = read_json(required(cli, "baseline-manifest")?)?;
    let utility: PacketManifest = read_json(required(cli, "utility-manifest")?)?;
    let report = audit_pair(&baseline, &utility)?;
    print_audit(&report);
    Ok(if report.passed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

fn context(cli: &Cli) -> Result<ExitCode, GoalError> {
    let reference = read_bytes(required(cli, "reference")?)?;
    let candidate = CandidateIdentity {
        name: required(cli, "candidate-name")?.to_string(),
        version: required(cli, "candidate-version")?.to_string(),
    };
    let cost = cli
        .flags
        .get("cost-micro-usd")
        .map_or(Ok(0), |value| value.parse::<u64>())
        .map_err(|_| GoalError::Invalid("invalid --cost-micro-usd".into()))?;
    let context = context_for(
        &reference,
        required(cli, "run-id")?,
        candidate,
        cli.flags.get("nomination-id").cloned(),
        cost,
    )?;
    let out = required(cli, "out")?;
    write_json(Path::new(out), &context)?;
    println!("wrote context {out}");
    Ok(ExitCode::SUCCESS)
}

fn outcomes(cli: &Cli) -> Result<ExitCode, GoalError> {
    let manifest_path = required(cli, "manifest")?;
    let manifest: PacketManifest = read_json(manifest_path)?;
    let evidence_path = required(cli, "evidence")?;
    let evidence_bytes = read_bytes(evidence_path)?;
    let evidence: Evidence = parse(&evidence_bytes, evidence_path)?;
    let outcomes = outcomes_from_evidence(&manifest, &evidence, &digest(&evidence_bytes))?;
    let out = required(cli, "out")?;
    write_json(Path::new(out), &outcomes)?;
    let accepted = outcomes.cases.iter().filter(|row| row.accepted).count();
    println!(
        "wrote audited outcomes {out}: {accepted}/{} training cases accepted",
        outcomes.cases.len()
    );
    Ok(ExitCode::SUCCESS)
}

fn utility(cli: &Cli) -> Result<ExitCode, GoalError> {
    let outcomes_path = required(cli, "outcomes")?;
    let outcomes: qoredb_goals::retrieval_pilot::TrainingOutcomes = read_json(outcomes_path)?;
    let corpus_path = required(cli, "corpus")?;
    let corpus: CorpusFile = read_json(corpus_path)?;
    validate_corpus(&corpus)?;
    let index = utility_from_outcomes(&outcomes, &corpus.docs, DEFAULT_UTILITY_WEIGHT)?;
    let out = required(cli, "out")?;
    write_json(Path::new(out), &index)?;
    println!(
        "wrote frozen utility {out}: {} docs, weight {DEFAULT_UTILITY_WEIGHT}",
        index.docs.len()
    );
    Ok(ExitCode::SUCCESS)
}

fn score(cli: &Cli) -> Result<ExitCode, GoalError> {
    let baseline_path = required(cli, "baseline-manifest")?;
    let baseline: PacketManifest = read_json(baseline_path)?;
    let baseline_evidence_path = required(cli, "baseline-evidence")?;
    let baseline_evidence_bytes = read_bytes(baseline_evidence_path)?;
    let baseline_evidence: Evidence = parse(&baseline_evidence_bytes, baseline_evidence_path)?;
    let utility_path = required(cli, "utility-manifest")?;
    let utility: PacketManifest = read_json(utility_path)?;
    let utility_evidence_path = required(cli, "utility-evidence")?;
    let utility_evidence_bytes = read_bytes(utility_evidence_path)?;
    let utility_evidence: Evidence = parse(&utility_evidence_bytes, utility_evidence_path)?;
    let report = score_arms(
        &baseline,
        &baseline_evidence,
        &digest(&baseline_evidence_bytes),
        &utility,
        &utility_evidence,
        &digest(&utility_evidence_bytes),
    )?;
    let out = required(cli, "out")?;
    write_json(Path::new(out), &report)?;
    if cli.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "baseline {}/{} ({:.3}); utility {}/{} ({:.3}); delta {:+}",
            report.baseline.accepted,
            report.baseline.attempted,
            report.baseline.rate,
            report.utility.accepted,
            report.utility.attempted,
            report.utility.rate,
            report.paired.delta
        );
        println!(
            "pair: utility-only {}, baseline-only {}, both {}, neither {}",
            report.paired.utility_only,
            report.paired.baseline_only,
            report.paired.both_accepted,
            report.paired.neither
        );
        println!("wrote {out}");
    }
    Ok(ExitCode::SUCCESS)
}

fn print_audit(report: &AuditReport) {
    for check in &report.checks {
        println!(
            "[{}] {}: {}",
            if check.passed { "pass" } else { "FAIL" },
            check.name,
            check.detail
        );
    }
    for limitation in &report.limitations {
        println!("  limit: {limitation}");
    }
}

fn ensure_separate(public: &Path, private: &Path) -> Result<(), GoalError> {
    if public == private || public.starts_with(private) || private.starts_with(public) {
        return Err(GoalError::Invalid(
            "public and private directories must be separate and non-nested".into(),
        ));
    }
    Ok(())
}

fn parse_usize(cli: &Cli, name: &str, default: usize) -> Result<usize, GoalError> {
    cli.flags.get(name).map_or(Ok(default), |value| {
        value
            .parse::<usize>()
            .map_err(|_| GoalError::Invalid(format!("invalid --{name}")))
    })
}

fn required<'a>(cli: &'a Cli, name: &str) -> Result<&'a str, GoalError> {
    cli.flags
        .get(name)
        .map(String::as_str)
        .ok_or_else(|| GoalError::Invalid(format!("missing required --{name}")))
}

fn read_bytes(path: impl AsRef<Path>) -> Result<Vec<u8>, GoalError> {
    const MAX_RECORD_BYTES: u64 = 4 * 1024 * 1024;
    let path = path.as_ref();
    let metadata = fs::metadata(path)?;
    if metadata.len() > MAX_RECORD_BYTES {
        return Err(GoalError::Invalid(format!(
            "{}: record exceeds 4 MiB",
            path.display()
        )));
    }
    fs::read(path).map_err(GoalError::from)
}

fn read_json<T: DeserializeOwned>(path: impl AsRef<Path>) -> Result<T, GoalError> {
    let path = path.as_ref();
    let bytes = read_bytes(path)?;
    parse(&bytes, &path.display().to_string())
}

fn parse<T: DeserializeOwned>(bytes: &[u8], label: &str) -> Result<T, GoalError> {
    serde_json::from_slice(bytes).map_err(|error| GoalError::Invalid(format!("{label}: {error}")))
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), GoalError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
}

fn digest(bytes: &[u8]) -> String {
    qoredb_goals::canonical::sha256_hex(bytes)
}
