//! Offline calibration CLI for the QoreDB physical storage policy.
//!
//! This tool only trains and evaluates. It writes an artifact solely to the
//! explicit output path the caller supplies; it never deploys, registers or
//! activates a model in a store.

use std::process::ExitCode;

use qoredb_storage_ml::{
    CalibrationConfig, MAX_EPOCHS, Provenance, TrainConfig, calibrate, load_jsonl_frames,
};

const USAGE: &str = "usage: storage_ml_calibrate TRAIN.jsonl HELDOUT.jsonl MODEL_OUT.json [--epochs N] [--threshold RATIO] [--synthetic-screening]";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("storage_ml_calibrate: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut positional = Vec::new();
    let mut epochs = TrainConfig::default().epochs;
    let mut threshold = CalibrationConfig::default().attempt_threshold;
    let mut provenance = Provenance::CallerSuppliedUnverified;

    let mut args = std::env::args().skip(1);
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--epochs" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--epochs needs a value".to_string())?;
                epochs = value
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --epochs value {value:?}"))?;
            }
            "--threshold" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--threshold needs a value".to_string())?;
                threshold = value
                    .parse::<f32>()
                    .map_err(|_| format!("invalid --threshold value {value:?}"))?;
            }
            "--synthetic-screening" => {
                provenance = Provenance::SyntheticScreeningOnly;
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option {other:?}\n{USAGE}"));
            }
            other => positional.push(other.to_string()),
        }
    }

    if positional.len() != 3 {
        return Err(USAGE.to_string());
    }
    if epochs > MAX_EPOCHS {
        return Err(format!("--epochs must not exceed {MAX_EPOCHS}"));
    }
    let train_path = std::fs::canonicalize(&positional[0])
        .map_err(|error| format!("cannot resolve train fixture: {error}"))?;
    let heldout_path = std::fs::canonicalize(&positional[1])
        .map_err(|error| format!("cannot resolve heldout fixture: {error}"))?;
    if train_path == heldout_path {
        return Err("train and held-out fixtures must be separate files".into());
    }
    let output = positional[2].clone();
    let output_path = std::path::Path::new(&output);
    let output_identity = std::fs::canonicalize(output_path)
        .or_else(|_| std::path::absolute(output_path))
        .map_err(|error| format!("cannot resolve model output: {error}"))?;
    if output_identity == train_path || output_identity == heldout_path {
        return Err("model output must not overwrite a calibration fixture".into());
    }

    let train = load_jsonl_frames(&train_path)
        .map_err(|error| format!("cannot load train fixture: {error}"))?;
    let heldout = load_jsonl_frames(&heldout_path)
        .map_err(|error| format!("cannot load heldout fixture: {error}"))?;

    let config = CalibrationConfig {
        train: TrainConfig {
            epochs,
            learning_rate: TrainConfig::default().learning_rate,
            seed: TrainConfig::default().seed,
        },
        attempt_threshold: threshold,
        provenance,
    };
    let (model, report) =
        calibrate(&train.frames, &heldout.frames, &config).map_err(|error| error.to_string())?;

    model
        .save(&output)
        .map_err(|error| format!("cannot write model artifact {output}: {error}"))?;
    let json = report
        .to_json_pretty()
        .map_err(|error| format!("cannot serialize report: {error}"))?;
    println!("{json}");
    eprintln!(
        "wrote screening-only model artifact to {output}; not deployed. Held-out comparison is not a qualification claim."
    );
    Ok(())
}
