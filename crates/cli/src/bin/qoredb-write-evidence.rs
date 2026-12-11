use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod write_evidence;

use write_evidence::{Result, pressure, report};

const USAGE: &str = "usage:
  qoredb-write-evidence watch OUTPUT MAJOR:MINOR PERIOD_MS WALL_SECS -- COMMAND [ARGS...]
  qoredb-write-evidence inspect STUDY_JSON PRESSURE_JSONL TRACE_FILES...
  qoredb-write-evidence inspect-by-span STUDY_JSON PRESSURE_JSONL TRACE_FILES...

Only for the diagnostic write study. Pressure is host-wide, not process I/O.";

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match run(&args) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("{error}\n{USAGE}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[OsString]) -> Result<u8> {
    match args.first().and_then(|arg| arg.to_str()) {
        Some("watch") if args.len() >= 7 && args[5] == "--" => pressure::watch(
            Path::new(&args[1]),
            text(&args[2])?,
            parse_num(&args[3])?,
            parse_num(&args[4])?,
            &args[6..],
        ),
        Some("inspect" | "inspect-by-span") if args.len() >= 4 => {
            let trace_paths: Vec<_> = args[3..].iter().map(PathBuf::from).collect();
            let by_span = args[0] == "inspect-by-span";
            let outcome = report::inspect(
                Path::new(&args[1]),
                Path::new(&args[2]),
                &trace_paths,
                by_span,
            )?;
            let mut stdout = std::io::stdout().lock();
            serde_json::to_writer_pretty(&mut stdout, &outcome).map_err(|err| err.to_string())?;
            stdout.write_all(b"\n").map_err(|err| err.to_string())?;
            Ok(if outcome.all_mapped { 0 } else { 3 })
        }
        Some("--help" | "-h") => {
            println!("{USAGE}");
            Ok(0)
        }
        _ => Err("missing or invalid command arguments".into()),
    }
}

fn text(value: &OsStr) -> Result<&str> {
    value
        .to_str()
        .ok_or_else(|| "expected ASCII argument".into())
}

fn parse_num(value: &OsStr) -> Result<u64> {
    text(value)?
        .parse()
        .map_err(|_| "expected positive integer argument".into())
}
