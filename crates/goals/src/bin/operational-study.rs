//! Operator CLI for the operational-failure calibration.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use qoredb_goals::GoalError;
use qoredb_goals::operational::fixture::{audit, load_cases, load_expected, load_prior, tasksheet};
use qoredb_goals::operational::report::{calibration, compare};
use qoredb_goals::operational::run::{RunOptions, run, validate_archived};
use qoredb_goals::operational::types::{CaseSpec, ExpectedFile, Split, VerificationReport};
use qoredb_goals::operational::verify::verify;
use qoredb_goals::reasoning::types::ReasoningReceipt;
use serde::Serialize;
use serde::de::DeserializeOwned;

const USAGE: &str = "\
operational-study — executable import/cursor decisions and scheduling subsets

Usage:
  operational-study audit --cases FILE --expected FILE --prior-cases A,B
  operational-study tasksheet --cases FILE --run-id ID --split train|holdout
      [--checklist FILE] --out FILE
  operational-study run --tasksheet FILE --out DIR --run-id ID --stage ID
      --config FILE --model P/M --variant ID --agent ID --opencode PATH
      --workspace DIR --max-wall-secs N --max-cost-usd F --cap-tokens N
      --answer-byte-ceiling N
  operational-study score --cases FILE --expected FILE --answers FILE
      --split train|holdout --out FILE [--json]
  operational-study compare --cases FILE --expected FILE --baseline-answers FILE
      --advisory-answers FILE --baseline-dir DIR --advisory-dir DIR --out FILE [--json]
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
            eprintln!("operational-study: {message}");
            return ExitCode::from(2);
        }
    };
    match execute(cli) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("operational-study: {error}");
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
    Ok(Some(Cli {
        command: command.ok_or("no command supplied")?,
        flags,
        json,
    }))
}

fn execute(cli: Cli) -> Result<ExitCode, GoalError> {
    let allowed: &[&str] = match cli.command.as_str() {
        "audit" => &["cases", "expected", "prior-cases"],
        "tasksheet" => &["cases", "run-id", "split", "checklist", "out"],
        "run" => &[
            "tasksheet",
            "out",
            "run-id",
            "stage",
            "config",
            "model",
            "variant",
            "agent",
            "opencode",
            "workspace",
            "max-wall-secs",
            "max-cost-usd",
            "cap-tokens",
            "answer-byte-ceiling",
        ],
        "score" => &["cases", "expected", "answers", "split", "out"],
        "compare" => &[
            "cases",
            "expected",
            "baseline-answers",
            "advisory-answers",
            "baseline-dir",
            "advisory-dir",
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
        "audit" => audit_cmd(&cli),
        "tasksheet" => tasksheet_cmd(&cli),
        "run" => run_cmd(&cli),
        "score" => score_cmd(&cli),
        "compare" => compare_cmd(&cli),
        other => Err(GoalError::Invalid(format!(
            "unknown command {other}; try --help"
        ))),
    }
}

fn audit_cmd(cli: &Cli) -> Result<ExitCode, GoalError> {
    let cases = load_cases(&read_bytes(required(cli, "cases")?)?)?;
    let expected = load_expected(&read_bytes(required(cli, "expected")?)?)?;
    let mut prior = Vec::new();
    for path in required(cli, "prior-cases")?.split(',') {
        if !path.trim().is_empty() {
            prior.extend(load_prior(&read_bytes(path)?)?);
        }
    }
    let checks = audit(&cases.cases, &expected, &prior)?;
    let passed = checks.iter().all(|check| check.passed);
    for check in &checks {
        println!(
            "[{}] {}: {}",
            if check.passed { "pass" } else { "FAIL" },
            check.name,
            check.detail
        );
    }
    Ok(if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

fn tasksheet_cmd(cli: &Cli) -> Result<ExitCode, GoalError> {
    let cases = load_cases(&read_bytes(required(cli, "cases")?)?)?;
    let split = parse_split(required(cli, "split")?)?;
    let mut sheet = tasksheet(&cases.cases, required(cli, "run-id")?, split)?;
    if let Some(path) = cli.flags.get("checklist") {
        let checklist = fs::read_to_string(path)?;
        sheet.instructions.push_str("\n\nAdvisory checklist:\n");
        sheet.instructions.push_str(&checklist);
    }
    write_json(Path::new(required(cli, "out")?), &sheet)?;
    println!("wrote tasksheet with {} cases", sheet.cases.len());
    Ok(ExitCode::SUCCESS)
}

fn run_cmd(cli: &Cli) -> Result<ExitCode, GoalError> {
    let options = RunOptions {
        tasksheet_path: PathBuf::from(required(cli, "tasksheet")?),
        out_dir: PathBuf::from(required(cli, "out")?),
        run_id: required(cli, "run-id")?.to_string(),
        stage: required(cli, "stage")?.to_string(),
        workspace: PathBuf::from(required(cli, "workspace")?),
        config: PathBuf::from(required(cli, "config")?),
        opencode: required(cli, "opencode")?.to_string(),
        model: required(cli, "model")?.to_string(),
        variant: required(cli, "variant")?.to_string(),
        agent: required(cli, "agent")?.to_string(),
        max_wall_secs: parse_u64(cli, "max-wall-secs")?,
        max_cost_usd: parse_f64(cli, "max-cost-usd")?,
        cap_tokens: parse_u64(cli, "cap-tokens")?,
        answer_byte_ceiling: parse_u64(cli, "answer-byte-ceiling")?,
    };
    let receipt = run(&options)?;
    println!(
        "{} cost ${:.6}, gen {}+{} = {}, input {}, wall {} ms{}",
        receipt.stage,
        receipt.cost_usd_reported,
        receipt.tokens.output,
        receipt.tokens.reasoning,
        receipt.tokens.output + receipt.tokens.reasoning,
        receipt.tokens.input,
        receipt.wall_ms,
        receipt
            .refusal
            .as_ref()
            .map(|reason| format!(" REFUSED: {reason}"))
            .unwrap_or_default()
    );
    Ok(if receipt.refused {
        ExitCode::from(3)
    } else {
        ExitCode::SUCCESS
    })
}

fn score_cmd(cli: &Cli) -> Result<ExitCode, GoalError> {
    let cases = load_cases(&read_bytes(required(cli, "cases")?)?)?;
    let expected = load_expected(&read_bytes(required(cli, "expected")?)?)?;
    let answers = read_bytes(required(cli, "answers")?)?;
    let selected = select_split(&cases.cases, required(cli, "split")?)?;
    let report = verify(&answers, &selected, &expected)?;
    let calibration = calibration(&report, &selected);
    write_json(Path::new(required(cli, "out")?), &calibration)?;
    if cli.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&calibration).map_err(GoalError::from)?
        );
    } else {
        println!(
            "accepted {} semantic {} invalid {} missing {} duplicate {} unsupported {}",
            calibration.accepted,
            calibration.semantic,
            calibration.invalid,
            calibration.missing,
            calibration.duplicate,
            calibration.unsupported
        );
        for row in &calibration.per_domain {
            println!(
                "  {}: accepted {} semantic {} invalid {}",
                row.key, row.accepted, row.semantic, row.invalid
            );
        }
        for case in &calibration.semantic_cases {
            println!(
                "  semantic: {} {}",
                case.case_id,
                case.reason.as_deref().unwrap_or("")
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn compare_cmd(cli: &Cli) -> Result<ExitCode, GoalError> {
    let cases = load_cases(&read_bytes(required(cli, "cases")?)?)?;
    let expected = load_expected(&read_bytes(required(cli, "expected")?)?)?;
    let selected = select_split(&cases.cases, "holdout")?;
    let (baseline_report, baseline_receipt) = archived(
        required(cli, "baseline-dir")?,
        required(cli, "baseline-answers")?,
        &selected,
        &expected,
    )?;
    let (advisory_report, advisory_receipt) = archived(
        required(cli, "advisory-dir")?,
        required(cli, "advisory-answers")?,
        &selected,
        &expected,
    )?;
    let report = compare(
        &baseline_report,
        &advisory_report,
        &baseline_receipt,
        &advisory_receipt,
        &selected,
    )?;
    write_json(Path::new(required(cli, "out")?), &report)?;
    if cli.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(GoalError::from)?
        );
    } else {
        println!(
            "baseline accepted {}/{}; advisory accepted {}/{}; advisory-only {} baseline-only {} both {} neither {}",
            report.baseline.accepted,
            selected.len(),
            report.advisory.accepted,
            selected.len(),
            report.advisory_only,
            report.baseline_only,
            report.both,
            report.neither
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn archived(
    dir: &str,
    answers_path: &str,
    cases: &[CaseSpec],
    expected: &ExpectedFile,
) -> Result<(VerificationReport, ReasoningReceipt), GoalError> {
    let dir = Path::new(dir);
    let receipt: ReasoningReceipt = read_json(&dir.join("usage.json"))?;
    let raw = read_bytes(&dir.join("raw.jsonl").display().to_string())?;
    let answers = read_bytes(answers_path)?;
    validate_archived(&receipt, &raw, &answers)?;
    let report = verify(&answers, cases, expected)?;
    Ok((report, receipt))
}

fn select_split(cases: &[CaseSpec], split: &str) -> Result<Vec<CaseSpec>, GoalError> {
    let wanted = parse_split(split)?;
    let selected: Vec<_> = cases
        .iter()
        .filter(|case| case.split == wanted)
        .cloned()
        .collect();
    if selected.is_empty() {
        return Err(GoalError::Invalid(format!("no {split} cases")));
    }
    Ok(selected)
}

fn parse_split(value: &str) -> Result<Split, GoalError> {
    match value {
        "train" => Ok(Split::Train),
        "holdout" => Ok(Split::Holdout),
        other => Err(GoalError::Invalid(format!(
            "split must be train or holdout, got {other}"
        ))),
    }
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, GoalError> {
    serde_json::from_slice(&read_bytes(&path.display().to_string())?).map_err(GoalError::from)
}

fn read_bytes(path: &str) -> Result<Vec<u8>, GoalError> {
    const MAX: u64 = 64 * 1024 * 1024;
    let metadata = fs::metadata(path)?;
    if metadata.len() > MAX {
        return Err(GoalError::Invalid(format!("{path} exceeds 64 MiB")));
    }
    fs::read(path).map_err(GoalError::from)
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), GoalError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
}

fn required<'a>(cli: &'a Cli, name: &str) -> Result<&'a str, GoalError> {
    cli.flags
        .get(name)
        .map(String::as_str)
        .ok_or_else(|| GoalError::Invalid(format!("missing required --{name}")))
}

fn parse_u64(cli: &Cli, name: &str) -> Result<u64, GoalError> {
    required(cli, name)?
        .parse::<u64>()
        .map_err(|_| GoalError::Invalid(format!("invalid --{name}")))
}

fn parse_f64(cli: &Cli, name: &str) -> Result<f64, GoalError> {
    required(cli, name)?
        .parse::<f64>()
        .map_err(|_| GoalError::Invalid(format!("invalid --{name}")))
}
