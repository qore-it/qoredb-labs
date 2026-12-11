//! Operator CLI for the typed reasoning study.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use qoredb_goals::GoalError;
use qoredb_goals::reasoning::fixture::{
    audit, load_cases, load_prior_cases, load_typed, tasksheet,
};
use qoredb_goals::reasoning::report::{BudgetEvidence, calibration, matched, plan};
use qoredb_goals::reasoning::run::{RunOptions, run};
use qoredb_goals::reasoning::types::{CaseSpec, Phase, ReasoningReceipt, Split};
use qoredb_goals::reasoning::verify::verify;
use serde::Serialize;
use serde::de::DeserializeOwned;

const USAGE: &str = "\
reasoning-study — typed-answer calibration and matched single vs draft/review

Usage:
  reasoning-study audit --cases FILE --typed FILE --prior-cases A,B [--json]
  reasoning-study tasksheet --cases FILE --run-id ID --split train|holdout --out FILE
  reasoning-study review-tasksheet --tasksheet FILE --draft FILE --out FILE
  reasoning-study run --tasksheet FILE --out DIR --run-id ID --stage ID
      --phase single|draft|review --config FILE --model P/M --variant ID
      --agent ID --opencode PATH --workspace DIR --max-wall-secs N
      --max-cost-usd F --cap-tokens N --answer-byte-ceiling N
  reasoning-study score --cases FILE --typed FILE --answers FILE --split train|holdout
      --out FILE [--json]
  reasoning-study plan --budget-evidence FILE --model P/M --variant ID
      --single-cap N --draft-cap N --review-cap N --out FILE
  reasoning-study matched --cases FILE --typed FILE --single-answers FILE
      --review-answers FILE --single-dir DIR --draft-dir DIR --review-dir DIR
      --out FILE [--json]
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
            eprintln!("reasoning-study: {message}");
            return ExitCode::from(2);
        }
    };
    match execute(cli) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("reasoning-study: {error}");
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
        "audit" => &["cases", "typed", "prior-cases"],
        "tasksheet" => &["cases", "run-id", "split", "out"],
        "review-tasksheet" => &["tasksheet", "draft", "out"],
        "run" => &[
            "tasksheet",
            "out",
            "run-id",
            "stage",
            "phase",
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
        "score" => &["cases", "typed", "answers", "split", "out"],
        "plan" => &[
            "budget-evidence",
            "model",
            "variant",
            "single-cap",
            "draft-cap",
            "review-cap",
            "out",
        ],
        "matched" => &[
            "cases",
            "typed",
            "single-answers",
            "review-answers",
            "single-dir",
            "draft-dir",
            "review-dir",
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
        "review-tasksheet" => review_tasksheet_cmd(&cli),
        "run" => run_cmd(&cli),
        "score" => score_cmd(&cli),
        "plan" => plan_cmd(&cli),
        "matched" => matched_cmd(&cli),
        other => Err(GoalError::Invalid(format!(
            "unknown command {other}; try --help"
        ))),
    }
}

fn audit_cmd(cli: &Cli) -> Result<ExitCode, GoalError> {
    let cases = load_cases(&read_bytes(required(cli, "cases")?)?)?;
    let typed = load_typed(&read_bytes(required(cli, "typed")?)?)?;
    let mut prior = Vec::new();
    for path in required(cli, "prior-cases")?.split(',') {
        if path.trim().is_empty() {
            continue;
        }
        prior.extend(load_prior_cases(&read_bytes(path)?)?);
    }
    let checks = audit(&cases.cases, &typed, &prior)?;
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
    let split = match required(cli, "split")? {
        "train" => Split::Train,
        "holdout" => Split::Holdout,
        other => {
            return Err(GoalError::Invalid(format!(
                "split must be train or holdout, got {other}"
            )));
        }
    };
    let sheet = tasksheet(&cases.cases, required(cli, "run-id")?, split)?;
    write_json(Path::new(required(cli, "out")?), &sheet)?;
    println!("wrote tasksheet with {} cases", sheet.cases.len());
    Ok(ExitCode::SUCCESS)
}

fn review_tasksheet_cmd(cli: &Cli) -> Result<ExitCode, GoalError> {
    let base: qoredb_goals::reasoning::types::Tasksheet =
        read_json(Path::new(required(cli, "tasksheet")?))?;
    let draft = read_bytes(required(cli, "draft")?)?;
    let sheet = qoredb_goals::reasoning::fixture::review_tasksheet(&base, &draft)?;
    write_json(Path::new(required(cli, "out")?), &sheet)?;
    println!("wrote review tasksheet with {} cases", sheet.cases.len());
    Ok(ExitCode::SUCCESS)
}

fn run_cmd(cli: &Cli) -> Result<ExitCode, GoalError> {
    let phase = match required(cli, "phase")? {
        "single" => Phase::Single,
        "draft" => Phase::Draft,
        "review" => Phase::Review,
        other => {
            return Err(GoalError::Invalid(format!(
                "phase must be single, draft or review, got {other}"
            )));
        }
    };
    let options = RunOptions {
        tasksheet_path: PathBuf::from(required(cli, "tasksheet")?),
        out_dir: PathBuf::from(required(cli, "out")?),
        run_id: required(cli, "run-id")?.to_string(),
        stage: required(cli, "stage")?.to_string(),
        phase,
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
        "{} {} :: cost ${:.6}, gen {}+{} = {}, input {}, wall {} ms{}",
        receipt.stage,
        match receipt.phase {
            Phase::Single => "single",
            Phase::Draft => "draft",
            Phase::Review => "review",
        },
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
    let typed = load_typed(&read_bytes(required(cli, "typed")?)?)?;
    let answers = read_bytes(required(cli, "answers")?)?;
    let selected = select_split(&cases.cases, required(cli, "split")?)?;
    let report = verify(&answers, &typed, &selected)?;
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
                row.domain, row.accepted, row.semantic, row.invalid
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

fn plan_cmd(cli: &Cli) -> Result<ExitCode, GoalError> {
    let bytes = read_bytes(required(cli, "budget-evidence")?)?;
    let evidence: BudgetEvidence = serde_json::from_slice(&bytes)
        .map_err(|error| GoalError::Invalid(format!("budget evidence: {error}")))?;
    let built = plan(
        &evidence,
        &bytes,
        required(cli, "model")?,
        required(cli, "variant")?,
        parse_u64(cli, "single-cap")?,
        parse_u64(cli, "draft-cap")?,
        parse_u64(cli, "review-cap")?,
    )?;
    write_json(Path::new(required(cli, "out")?), &built)?;
    println!(
        "matched plan: single {} = draft {} + review {}",
        built.single_cap, built.draft_cap, built.review_cap
    );
    Ok(ExitCode::SUCCESS)
}

fn matched_cmd(cli: &Cli) -> Result<ExitCode, GoalError> {
    let cases = load_cases(&read_bytes(required(cli, "cases")?)?)?;
    let typed = load_typed(&read_bytes(required(cli, "typed")?)?)?;
    let single_answers = read_bytes(required(cli, "single-answers")?)?;
    let review_answers = read_bytes(required(cli, "review-answers")?)?;
    let selected = select_split(&cases.cases, "holdout")?;
    let single = verify(&single_answers, &typed, &selected)?;
    let review = verify(&review_answers, &typed, &selected)?;
    let single_receipt = read_receipt(required(cli, "single-dir")?, Some(&single_answers))?;
    let draft_receipt = read_receipt(required(cli, "draft-dir")?, None)?;
    let review_receipt = read_receipt(required(cli, "review-dir")?, Some(&review_answers))?;
    let report = matched(
        &single,
        &review,
        &[single_receipt],
        &[draft_receipt, review_receipt],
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
            "single accepted {}/{}; review accepted {}/{}; review-only {} single-only {} both {} neither {}",
            report.single.accepted,
            selected.len(),
            report.review.accepted,
            selected.len(),
            report.review_only,
            report.single_only,
            report.both,
            report.neither
        );
        println!(
            "caps: single {} vs review {} (equal {})",
            report.single.cap_sum, report.review.cap_sum, report.cap_sums_equal
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn select_split(cases: &[CaseSpec], split: &str) -> Result<Vec<CaseSpec>, GoalError> {
    let wanted = match split {
        "train" => Split::Train,
        "holdout" => Split::Holdout,
        other => {
            return Err(GoalError::Invalid(format!(
                "split must be train or holdout, got {other}"
            )));
        }
    };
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

fn read_receipt(dir: &str, supplied: Option<&[u8]>) -> Result<ReasoningReceipt, GoalError> {
    let dir = Path::new(dir);
    let receipt: ReasoningReceipt = read_json(&dir.join("usage.json"))?;
    let raw = read_bytes(&dir.join("raw.jsonl").display().to_string())?;
    let answers = read_bytes(&dir.join("answers.json").display().to_string())?;
    if supplied.is_some_and(|bytes| bytes != answers) {
        return Err(GoalError::Invalid(
            "supplied answers differ from the archived response".into(),
        ));
    }
    qoredb_goals::reasoning::run::validate_archived_response(&receipt, &raw, &answers)?;
    Ok(receipt)
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, GoalError> {
    let bytes = read_bytes(&path.display().to_string())?;
    serde_json::from_slice(&bytes).map_err(GoalError::from)
}

fn read_bytes(path: &str) -> Result<Vec<u8>, GoalError> {
    const MAX: u64 = 4 * 1024 * 1024;
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() || metadata.len() > MAX {
        return Err(GoalError::Invalid(format!("{path} exceeds 4 MiB")));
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
