//! Named branch creation, listing and branch-pin handling.

use std::fs;
use std::io::{Read, Write};

use qoredb::{BranchCut, Store, StoreId};
use serde::Deserialize;

use crate::args::Args;
use crate::commands::{open, parse_hex16, read_cut};
use crate::output;
use crate::{Failure, Result, fail};

const MAX_BRANCH_BYTES: usize = 256;
const MAX_CUT_BYTES: usize = 4096;
const MAX_BRANCH_ROWS: usize = 256;
const DEFAULT_BRANCH_ROWS: usize = 64;

/// The explicitly selected named branch, or `None` for the original main wiring.
pub fn selected(args: &Args) -> Result<Option<&str>> {
    match args.value("branch") {
        None | Some("main") => Ok(None),
        Some(name) => {
            validate_name(name, "--branch")?;
            Ok(Some(name))
        }
    }
}

/// Commands that only ever operate on main must not accept `--branch` at all.
pub fn reject_main_only(args: &Args, command: &str) -> Result<()> {
    if args.has("branch") {
        return Err(Failure::usage(format!(
            "{command} is main-only; --branch is not supported"
        )));
    }
    Ok(())
}

fn validate_name(name: &str, label: &str) -> Result<()> {
    if name.is_empty() {
        return Err(Failure::usage(format!("{label} must not be empty")));
    }
    if name.len() > MAX_BRANCH_BYTES {
        return Err(Failure::usage(format!(
            "{label} exceeds {MAX_BRANCH_BYTES} bytes"
        )));
    }
    Ok(())
}

/// Read a branch cut from `--cut FILE`, or pin `--branch NAME` at `--at SEQ`
/// (its head when `--at` is absent). `--cut` and `--at` are exclusive.
pub fn read_branch_cut(store: &Store, args: &Args, branch: &str) -> Result<BranchCut> {
    if args.value("cut").is_some() && args.value("at").is_some() {
        return Err(Failure::usage("--cut and --at are mutually exclusive"));
    }
    if let Some(path) = args.value("cut") {
        let cut = parse_branch_cut(&read_document(path)?)?;
        if cut.branch != branch {
            return Err(Failure::usage(format!(
                "branch cut is for {:?}, not {:?}",
                cut.branch, branch
            )));
        }
        return Ok(cut);
    }
    let at = args.optional_u64("at")?;
    store.branch_pin(branch, at).map_err(fail)
}

fn read_document(path: &str) -> Result<Vec<u8>> {
    let source: Box<dyn Read> = if path == "-" {
        Box::new(std::io::stdin())
    } else {
        Box::new(fs::File::open(path).map_err(fail)?)
    };
    let mut bytes = Vec::new();
    source
        .take(MAX_CUT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(fail)?;
    if bytes.len() > MAX_CUT_BYTES {
        return Err(Failure::new(format!(
            "branch cut document exceeds {MAX_CUT_BYTES} bytes"
        )));
    }
    Ok(bytes)
}

pub(crate) fn parse_branch_cut(bytes: &[u8]) -> Result<BranchCut> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Pin {
        store_id: Identity,
        branch: String,
        branch_id: Identity,
        sequence: u64,
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Identity {
        Hex(String),
        Array([u8; 16]),
    }
    fn identity(value: Identity, field: &str) -> Result<StoreId> {
        match value {
            Identity::Hex(text) => parse_hex16(&text).map(StoreId).ok_or_else(|| {
                Failure::new(format!("branch cut {field} is not 32 hex characters"))
            }),
            Identity::Array(bytes) => Ok(StoreId(bytes)),
        }
    }
    let pin: Pin = serde_json::from_slice(bytes)
        .map_err(|error| Failure::new(format!("branch cut is not valid JSON: {error}")))?;
    validate_name(&pin.branch, "branch cut branch").map_err(|error| Failure::new(error.message))?;
    Ok(BranchCut {
        store_id: identity(pin.store_id, "store_id")?,
        branch: pin.branch,
        branch_id: identity(pin.branch_id, "branch_id")?,
        sequence: pin.sequence,
    })
}

/// The base cut for a fork. Main uses the ordinary Cut document (or a head
/// pin) and must belong to this store; a named parent uses a branch cut.
fn fork_base(store: &Store, args: &Args, parent: &str) -> Result<BranchCut> {
    if parent != "main" {
        validate_name(parent, "--from")?;
        return read_branch_cut(store, args, parent);
    }
    let cut = read_cut(store, args)?;
    let info = store.info().map_err(fail)?;
    if cut.store_id != info.store_id {
        return Err(Failure::new("cut store_id does not match this store"));
    }
    store.branch_pin("main", Some(cut.sequence)).map_err(fail)
}

pub fn fork(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "from",
        "at",
        "cut",
        "cache-bytes",
        "pretty",
        "tier-dir",
        "tier-pool",
        "tier-code",
    ])?;
    args.reject_extra_positionals(2)?;
    let root = args.arg(0, "ROOT")?;
    let name = args.arg(1, "NAME")?;
    validate_name(name, "NAME")?;
    if name == "main" {
        return Err(Failure::usage(
            "NAME \"main\" is reserved; choose a named branch",
        ));
    }
    if args.value("cut").is_some() && args.value("at").is_some() {
        return Err(Failure::usage("--cut and --at are mutually exclusive"));
    }
    let parent = args.value("from").unwrap_or("main");
    let mut store = open(root, args)?;
    let base = fork_base(&store, args, parent)?;
    let info = store.fork(name, &base).map_err(fail)?;
    emit(out, args, &output::to_value(&info)?)
}

pub fn branches(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "after",
        "rows",
        "cache-bytes",
        "pretty",
        "tier-dir",
        "tier-pool",
        "tier-code",
    ])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let after = args.value("after");
    if after.is_some_and(str::is_empty) {
        return Err(Failure::usage("--after must not be empty"));
    }
    let rows = match args.optional_usize("rows")? {
        None => DEFAULT_BRANCH_ROWS,
        Some(0) => return Err(Failure::usage("--rows must be at least 1")),
        Some(rows) if rows > MAX_BRANCH_ROWS => {
            return Err(Failure::usage(format!(
                "--rows must be in 1..={MAX_BRANCH_ROWS}"
            )));
        }
        Some(rows) => rows,
    };
    let store = open(root, args)?;
    let list = store.branches(after, rows).map_err(fail)?;
    emit(out, args, &output::to_value(&list)?)
}

pub fn emit(out: &mut dyn Write, args: &Args, value: &serde_json::Value) -> Result<()> {
    if args.has("pretty") {
        output::emit_pretty(out, value)
    } else {
        output::emit(out, value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_and_array_branch_cuts() {
        let body = br#"{"store_id":"000102030405060708090a0b0c0d0e0f",
            "branch":"feature","branch_id":[16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31],
            "sequence":9}"#;
        let cut = parse_branch_cut(body).unwrap();
        assert_eq!(cut.store_id.to_string(), "000102030405060708090a0b0c0d0e0f");
        assert_eq!(cut.branch, "feature");
        assert_eq!(cut.sequence, 9);
    }

    #[test]
    fn rejects_malformed_or_foreign_branch_cuts() {
        let bodies: [&[u8]; 5] = [
            br#"{"store_id":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15],"branch":"f","sequence":1}"#,
            br#"{"store_id":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15],"branch":"f","branch_id":[0,1,2],"sequence":1}"#,
            br#"{"store_id":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15],"branch":"f","branch_id":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,300],"sequence":1}"#,
            br#"{"store_id":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15],"branch":"","branch_id":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15],"sequence":1}"#,
            br#"{"store_id":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15],"branch":"f","branch_id":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15],"sequence":1,"extra":2}"#,
        ];
        for body in bodies {
            assert!(parse_branch_cut(body).is_err());
        }
    }
}
