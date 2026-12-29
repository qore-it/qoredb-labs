use crate::{Cli, open_existing_archive, read_bytes, required};
use qoredb_goals::{GoalError, canonical::sha256_hex, convergence};
use serde_json::{Value, json};
use std::{fs::File, io::Write, process::ExitCode};

mod deploy;
mod intervals;
mod prices;
mod tournament;
mod upstream;

pub(super) fn flags(command: &str) -> Option<&'static [&'static str]> {
    const INPUTS: &[&str] = &[
        "sources",
        "archive",
        "plan",
        "report",
        "sha256",
        "bin",
        "bin-sha256",
        "work",
        "trial-sha256",
        "scratch",
    ];
    Some(match command {
        "verify-intervals" => &["inventory", "inventory-sha256", "trace", "trace-sha256"],
        "tournament" => tournament::RUN,
        "verify-tournament" => tournament::VERIFY,
        "price-inputs" => &["file", "file-sha256", "file-bin", "wave", "wave-bin", "out"],
        "finite-prices" => &["plan", "inputs", "out"],
        "verify-prices" => &[
            "plan", "inputs", "report", "sha256", "file", "file-bin", "wave", "wave-bin",
        ],
        "upstream-study" => &["plan", "prices", "out"],
        "verify-upstream" => &["plan", "prices", "report", "sha256"],
        "research-intake" => &INPUTS[..2],
        "converge" => &["sources", "archive", "plan", "out"],
        "explain-convergence" => &["sources", "archive", "plan", "candidate", "scenario"],
        "verify-convergence" => &INPUTS[..5],
        "trial-convergence" => &INPUTS[..8],
        "verify-convergence-trial" => INPUTS,
        _ => return None,
    })
}

fn receipt(review: &Value, pin: &str) -> Value {
    json!({"schema":"qoredb-goals/convergence-receipt/v1","sha256":pin,
        "status":review["status"],"qualification_evidence":false,
        "designs":review["designs"],"scenarios":review["scenarios"].as_array().map(Vec::len),
        "cells":review["cells"],"simulations":review["simulations"],
        "joint_model_survivors":review["joint_model_survivors"],"joint_pareto":review["joint_pareto"]})
}

fn command(cli: &Cli) -> Result<Value, GoalError> {
    if matches!(cli.command.as_str(), "tournament" | "verify-tournament") {
        return tournament::run(cli);
    }
    if matches!(
        cli.command.as_str(),
        "price-inputs" | "finite-prices" | "verify-prices"
    ) {
        return prices::execute(cli);
    }
    if matches!(cli.command.as_str(), "upstream-study" | "verify-upstream") {
        return upstream::execute(cli);
    }
    let sources = read_bytes(required(cli, "sources")?)?;
    let history = if cli.flags.contains_key("archive") {
        open_existing_archive(cli)?.designs()?
    } else {
        convergence::bundled()?
    };
    if cli.command == "research-intake" {
        return convergence::research::index(&sources, &history);
    }
    let raw = read_bytes(required(cli, "plan")?)?;
    if cli.command == "explain-convergence" {
        return convergence::explain(
            &raw,
            &sources,
            &history,
            required(cli, "candidate")?,
            required(cli, "scenario")?,
        );
    }
    if cli.command == "converge" {
        let out = convergence::review(&raw, &sources, &history)?;
        let bytes = serde_json::to_vec(&out)?;
        let pin = sha256_hex(&bytes);
        if let Some(path) = cli.flags.get("out") {
            let mut file = File::create_new(path)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            return Ok(receipt(&out, &pin));
        }
        if cli.json {
            return Ok(out);
        }
        return Ok(receipt(&out, &pin));
    }
    let pin = required(cli, "sha256")?;
    let record = read_bytes(required(cli, "report")?)?;
    let out = convergence::verify(&raw, &sources, &history, &record, pin)?;
    if cli.command == "verify-convergence" {
        let mut result = receipt(&out, pin);
        result["verified"] = json!(true);
        return Ok(result);
    }
    deploy::execute(cli, &out, pin)
}

pub(super) fn run(cli: &Cli) -> Result<ExitCode, GoalError> {
    let review = cli.command == "verify-intervals";
    let value = if review {
        intervals::run(cli)?
    } else {
        command(cli)?
    };
    if cli.json {
        println!("{value}");
    } else {
        println!("{}", serde_json::to_string_pretty(&value)?);
    }
    Ok(if review && value["status"] != "timing_fit_only" {
        ExitCode::from(3)
    } else {
        ExitCode::SUCCESS
    })
}
