//! Guarded transactional submissions and durable outcome lookup.

use std::fs::File;
use std::io::{Read, Write};

use qoredb::{MAX_INPUT_LINE_BYTES, TransactionRequest, TransactionStatus};
use serde_json::Value;

use crate::args::Args;
use crate::commands::{open, read_cut};
use crate::output;
use crate::{Failure, Result, fail};

fn read_input(path: &str) -> Result<TransactionRequest> {
    let source: Box<dyn Read> = if path == "-" {
        Box::new(std::io::stdin())
    } else {
        Box::new(File::open(path).map_err(fail)?)
    };
    let mut bytes = Vec::new();
    source
        .take(MAX_INPUT_LINE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(fail)?;
    if bytes.len() > MAX_INPUT_LINE_BYTES {
        return Err(Failure::new(format!(
            "transaction document exceeds {MAX_INPUT_LINE_BYTES} bytes"
        )));
    }
    serde_json::from_slice(&bytes)
        .map_err(|error| Failure::new(format!("transaction request is not valid: {error}")))
}

fn emit(out: &mut dyn Write, args: &Args, value: &Value) -> Result<()> {
    if args.has("pretty") {
        output::emit_pretty(out, value)
    } else {
        output::emit(out, value)
    }
}

pub fn transact(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["cut", "at", "pretty", "cache-bytes"])?;
    args.reject_extra_positionals(2)?;
    let root = args.arg(0, "ROOT")?;
    let input = args.arg(1, "INPUT")?;
    if args.has("cut") == args.has("at") {
        return Err(Failure::usage(
            "transact requires exactly one of --cut FILE or --at SEQUENCE",
        ));
    }
    if input == "-" && args.value("cut") == Some("-") {
        return Err(Failure::usage("INPUT and --cut cannot both read stdin"));
    }
    let request = read_input(input)?;
    let mut store = open(root, args)?;
    let base = read_cut(&store, args)?;
    let outcome = store.transact(base, &request).map_err(fail)?;
    emit(out, args, &output::to_value(&outcome)?)?;
    if matches!(outcome.status, TransactionStatus::Conflict) {
        return Err(Failure {
            message: "transaction conflicted".to_string(),
            code: 3,
        });
    }
    Ok(())
}

pub fn outcome(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["pretty", "cache-bytes"])?;
    args.reject_extra_positionals(2)?;
    let root = args.arg(0, "ROOT")?;
    let request_id = args.arg(1, "REQUEST_ID")?;
    let store = open(root, args)?;
    let value = output::to_value(&store.outcome(request_id).map_err(fail)?)?;
    emit(out, args, &value)
}
