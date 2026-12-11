//! Operator-side repeat-plan, runner and scorer for the R04 retrieval trial.
//!
//! It never invents answers and never relaxes the exact verifier. `run` only
//! launches the configured responder CLI under the plan's frozen limits.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use qoredb_goals::GoalError;
use qoredb_goals::retrieval_pilot::{
    Arm, CaseFile, CorpusFile, PacketManifest, validate_case_file, validate_corpus,
};
use qoredb_goals::retrieval_repeat::overlap::audit_overlap;
use qoredb_goals::retrieval_repeat::plan::{PlanInput, build_plan};
use qoredb_goals::retrieval_repeat::run::{RunOptions, SingleOptions, run_plan, run_single};
use qoredb_goals::retrieval_repeat::score::{ScoreInput, score, write_score};
use qoredb_goals::retrieval_repeat::{GateCheck, RepeatPlan};
use serde::Serialize;
use serde::de::DeserializeOwned;

const USAGE: &str = "\
retrieval-repeat — repeated, counterbalanced operator trial for retrieval arms

Usage:
  retrieval-repeat overlap --cases FILE --prior-cases FILE --corpus FILE [--json]
  retrieval-repeat plan --baseline-manifest FILE --utility-manifest FILE
      --baseline-tasksheet FILE --utility-tasksheet FILE
      --order AB,BA,AB,BA --model PROVIDER/MODEL --variant ID --agent ID
      --max-wall-secs N --max-cost-usd F --max-study-usd F
      --output-token-ceiling N --answer-byte-ceiling N --out FILE
  retrieval-repeat run --plan FILE --lab DIR --workspace DIR --config FILE
      --opencode PATH [--resume]
  retrieval-repeat run-one --tasksheet FILE --out DIR --run-id ID --arm baseline|utility
      --model PROVIDER/MODEL --variant ID --agent ID --workspace DIR --config FILE
      --opencode PATH --max-wall-secs N --max-cost-usd F --max-study-usd F
      --output-token-ceiling N --answer-byte-ceiling N
  retrieval-repeat score --plan FILE --baseline-manifest FILE --utility-manifest FILE
      --baseline-reference FILE --utility-reference FILE --lab DIR --out FILE [--json]

The responder sees only one frozen task sheet per call. This tool never reads a
reference or an oracle answer into a prompt.
";

#[derive(Debug)]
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
            eprintln!("retrieval-repeat: {message}");
            return ExitCode::from(2);
        }
    };
    match execute(cli) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("retrieval-repeat: {error}");
            ExitCode::from(1)
        }
    }
}

fn parse_args() -> Result<Option<Cli>, String> {
    parse_args_from(std::env::args().skip(1))
}

fn parse_args_from<I: Iterator<Item = String>>(args: I) -> Result<Option<Cli>, String> {
    let mut command = None;
    let mut flags = BTreeMap::new();
    let mut json = false;
    let mut args = args;
    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            return Ok(None);
        }
        if arg == "--json" {
            json = true;
            continue;
        }
        if arg == "--resume" {
            flags.insert("resume".into(), "true".into());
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
        "overlap" => &["cases", "prior-cases", "corpus"],
        "plan" => &[
            "baseline-manifest",
            "utility-manifest",
            "baseline-tasksheet",
            "utility-tasksheet",
            "order",
            "model",
            "variant",
            "agent",
            "max-wall-secs",
            "max-cost-usd",
            "max-study-usd",
            "output-token-ceiling",
            "answer-byte-ceiling",
            "out",
        ],
        "run" => &["plan", "lab", "workspace", "config", "opencode", "resume"],
        "run-one" => &[
            "tasksheet",
            "out",
            "run-id",
            "arm",
            "workspace",
            "config",
            "opencode",
            "model",
            "variant",
            "agent",
            "max-wall-secs",
            "max-cost-usd",
            "max-study-usd",
            "output-token-ceiling",
            "answer-byte-ceiling",
        ],
        "score" => &[
            "plan",
            "baseline-manifest",
            "utility-manifest",
            "baseline-reference",
            "utility-reference",
            "lab",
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
        "overlap" => overlap(&cli),
        "plan" => plan(&cli),
        "run" => run(&cli),
        "run-one" => run_one(&cli),
        "score" => score_cmd(&cli),
        other => Err(GoalError::Invalid(format!(
            "unknown command {other}; try --help"
        ))),
    }
}

fn overlap(cli: &Cli) -> Result<ExitCode, GoalError> {
    let cases = read_cases(required(cli, "cases")?)?;
    let prior = read_cases(required(cli, "prior-cases")?)?;
    let corpus: CorpusFile = read_json(required(cli, "corpus")?)?;
    validate_corpus(&corpus)?;
    let report = audit_overlap(&cases.cases, &prior.cases, &corpus)?;
    for check in &report.checks {
        println!("[{}] {}: {}", mark(check), check.name, check.detail);
    }
    Ok(if report.passed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

fn plan(cli: &Cli) -> Result<ExitCode, GoalError> {
    let baseline_manifest: PacketManifest = read_json(required(cli, "baseline-manifest")?)?;
    let utility_manifest: PacketManifest = read_json(required(cli, "utility-manifest")?)?;
    let baseline_tasksheet_path = PathBuf::from(required(cli, "baseline-tasksheet")?);
    let utility_tasksheet_path = PathBuf::from(required(cli, "utility-tasksheet")?);
    let baseline_tasksheet = fs::read(&baseline_tasksheet_path)?;
    let utility_tasksheet = fs::read(&utility_tasksheet_path)?;
    let order: Vec<String> = required(cli, "order")?
        .split(',')
        .map(str::to_string)
        .collect();
    let input = PlanInput {
        baseline_manifest: &baseline_manifest,
        utility_manifest: &utility_manifest,
        baseline_tasksheet_path: &baseline_tasksheet_path,
        utility_tasksheet_path: &utility_tasksheet_path,
        baseline_tasksheet_bytes: &baseline_tasksheet,
        utility_tasksheet_bytes: &utility_tasksheet,
        order: &order,
        responder_model: required(cli, "model")?,
        responder_variant: required(cli, "variant")?,
        agent: required(cli, "agent")?,
        max_wall_secs: parse_u64(cli, "max-wall-secs")?,
        max_cost_usd: parse_f64(cli, "max-cost-usd")?,
        max_study_usd: parse_f64(cli, "max-study-usd")?,
        output_token_ceiling: parse_u64(cli, "output-token-ceiling")?,
        answer_byte_ceiling: parse_u64(cli, "answer-byte-ceiling")?,
    };
    let built = build_plan(&input)?;
    let out = required(cli, "out")?;
    write_json(Path::new(out), &built)?;
    println!(
        "planned {} paired repeats ({} responses) for {}",
        built.repeats,
        built.steps.len(),
        built.task.slug()
    );
    for step in &built.steps {
        println!(
            "  pos {:02} repeat {} {} prompt {} bytes",
            step.position,
            step.repeat,
            step.arm.as_str(),
            step.tasksheet_bytes
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn run(cli: &Cli) -> Result<ExitCode, GoalError> {
    let options = RunOptions {
        plan_path: PathBuf::from(required(cli, "plan")?),
        lab: PathBuf::from(required(cli, "lab")?),
        workspace: PathBuf::from(required(cli, "workspace")?),
        config: PathBuf::from(required(cli, "config")?),
        opencode: required(cli, "opencode")?.to_string(),
        resume: cli.flags.contains_key("resume"),
    };
    let summary = run_plan(&options)?;
    println!(
        "launched {}, skipped {}, refusals {}, reported spend ${:.6}",
        summary.launched, summary.skipped, summary.refused, summary.spent_usd
    );
    Ok(if summary.refused > 0 {
        ExitCode::from(3)
    } else {
        ExitCode::SUCCESS
    })
}

fn run_one(cli: &Cli) -> Result<ExitCode, GoalError> {
    let out_dir = PathBuf::from(required(cli, "out")?);
    let options = SingleOptions {
        tasksheet_path: PathBuf::from(required(cli, "tasksheet")?),
        out_dir: out_dir.clone(),
        run_id: required(cli, "run-id")?.to_string(),
        arm: Arm::parse(required(cli, "arm")?)?,
        workspace: PathBuf::from(required(cli, "workspace")?),
        config: PathBuf::from(required(cli, "config")?),
        opencode: required(cli, "opencode")?.to_string(),
        responder_model: required(cli, "model")?.to_string(),
        responder_variant: required(cli, "variant")?.to_string(),
        agent: required(cli, "agent")?.to_string(),
        max_wall_secs: parse_u64(cli, "max-wall-secs")?,
        max_cost_usd: parse_f64(cli, "max-cost-usd")?,
        max_study_usd: parse_f64(cli, "max-study-usd")?,
        output_token_ceiling: parse_u64(cli, "output-token-ceiling")?,
        answer_byte_ceiling: parse_u64(cli, "answer-byte-ceiling")?,
    };
    let receipt = run_single(&options)?;
    write_json(&out_dir.join("usage.json"), &receipt)?;
    println!(
        "one {} receipt: cost ${:.6}, tokens in/out/reasoning {}/{}/{}, wall {} ms",
        receipt.arm.as_str(),
        receipt.cost_usd_reported,
        receipt.tokens.input,
        receipt.tokens.output,
        receipt.tokens.reasoning,
        receipt.wall_ms
    );
    if receipt.refused {
        println!("REFUSED: {}", receipt.refusal.clone().unwrap_or_default());
        Ok(ExitCode::from(3))
    } else {
        Ok(ExitCode::SUCCESS)
    }
}

fn score_cmd(cli: &Cli) -> Result<ExitCode, GoalError> {
    let plan_bytes = fs::read(required(cli, "plan")?)?;
    let plan: RepeatPlan = serde_json::from_slice(&plan_bytes).map_err(GoalError::from)?;
    let baseline_manifest: PacketManifest = read_json(required(cli, "baseline-manifest")?)?;
    let utility_manifest: PacketManifest = read_json(required(cli, "utility-manifest")?)?;
    let baseline_reference = fs::read(required(cli, "baseline-reference")?)?;
    let utility_reference = fs::read(required(cli, "utility-reference")?)?;
    let lab = PathBuf::from(required(cli, "lab")?);
    let report = score(&ScoreInput {
        plan: &plan,
        baseline_manifest: &baseline_manifest,
        utility_manifest: &utility_manifest,
        baseline_reference: &baseline_reference,
        utility_reference: &utility_reference,
        lab: &lab,
    })?;
    let out = required(cli, "out")?;
    write_score(Path::new(out), &report)?;
    if cli.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        for pair in &report.repeats {
            println!(
                "repeat {}: baseline {}/{} utility {}/{} | changed {} vs {} (gain {:+})",
                pair.repeat,
                pair.baseline.accepted,
                report.case_count,
                pair.utility.accepted,
                report.case_count,
                pair.baseline.accepted_changed,
                pair.utility.accepted_changed,
                pair.changed_gain
            );
        }
        println!(
            "changed cases {} identical {} noise {} pooled gain {:+}",
            report.changed_cases,
            report.identical_cases,
            report.identical_noise,
            report.pooled_changed_gain
        );
        println!(
            "cost per independent success: baseline {:?}, utility {:?}",
            report.cost_per_success.baseline, report.cost_per_success.utility
        );
        println!(
            "admissible {} supported {}",
            report.gate.admissible, report.gate.supported
        );
        for check in &report.gate.checks {
            println!("[{}] {}: {}", mark(check), check.name, check.detail);
        }
        println!("wrote {out}");
    }
    Ok(ExitCode::SUCCESS)
}

fn mark(check: &GateCheck) -> &'static str {
    if check.passed { "pass" } else { "FAIL" }
}

fn read_cases(path: &str) -> Result<CaseFile, GoalError> {
    let file: CaseFile = read_json(path)?;
    validate_case_file(&file)?;
    Ok(file)
}

fn read_json<T: DeserializeOwned>(path: impl AsRef<Path>) -> Result<T, GoalError> {
    let bytes = read_bytes(path.as_ref())?;
    serde_json::from_slice(&bytes)
        .map_err(|error| GoalError::Invalid(format!("{}: {error}", path.as_ref().display())))
}

fn read_bytes(path: &Path) -> Result<Vec<u8>, GoalError> {
    const MAX: u64 = 4 * 1024 * 1024;
    let metadata = fs::metadata(path)?;
    if metadata.len() > MAX {
        return Err(GoalError::Invalid(format!(
            "{}: record exceeds 4 MiB",
            path.display()
        )));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_is_a_boolean_flag() {
        let cli = parse_args_from(std::iter::once("run".to_string()))
            .expect("command")
            .expect("cli");
        assert!(!cli.flags.contains_key("resume"));

        let cli = parse_args_from(["run".to_string(), "--resume".to_string()].into_iter())
            .expect("command")
            .expect("cli");
        assert_eq!(cli.flags.get("resume").map(String::as_str), Some("true"));
    }

    #[test]
    fn valued_flag_without_a_value_still_refuses() {
        let error = parse_args_from(["run".to_string(), "--plan".to_string()].into_iter())
            .expect_err("missing value");
        assert!(error.contains("--plan requires a value"));
    }
}
