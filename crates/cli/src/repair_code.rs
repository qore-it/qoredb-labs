//! Explicit offline repair of the systematic (4,2) coded pool.

use std::io::Write;
use std::path::Path;

use qoredb::{CodeRepairOptions, Store};

use crate::args::Args;
use crate::output;
use crate::{Failure, Result, fail};

const DEFAULT_RANGES: usize = 32;
const MAX_RANGES: usize = 256;

fn pair(args: &Args, name: &str) -> Result<Option<u8>> {
    match args.strict_u64(name)? {
        Some(index @ 0..=3) => Ok(Some(index as u8)),
        Some(_) => Err(Failure::usage(format!(
            "--{name} must be a pair index 0..=3"
        ))),
        None => Ok(None),
    }
}

fn source_dir(args: &Args) -> Result<Option<&Path>> {
    match args.value("source-dir") {
        None => Ok(None),
        Some("") => Err(Failure::usage("--source-dir must not be empty")),
        Some(dir) => Ok(Some(Path::new(dir))),
    }
}

pub fn run(args: &Args, out: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "tier-code",
        "after",
        "ranges",
        "reflink-repair",
        "source-dir",
        "group",
        "withhold",
        "cache-bytes",
        "pretty",
    ])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let code = crate::commands::tier_code(args)?
        .ok_or_else(|| Failure::usage("--tier-code DIR is required"))?;
    let after = args.strict_u64("after")?.unwrap_or(0);
    let ranges = args.strict_usize("ranges")?.unwrap_or(DEFAULT_RANGES);
    if !(1..=MAX_RANGES).contains(&ranges) {
        return Err(Failure::usage(format!("--ranges must be 1..={MAX_RANGES}")));
    }
    let group = pair(args, "group")?;
    let withhold = pair(args, "withhold")?;
    let source_dir = source_dir(args)?;
    let reflink = args.has("reflink-repair");
    if reflink && source_dir.is_some() {
        return Err(Failure::usage(
            "--reflink-repair cannot be combined with --source-dir",
        ));
    }
    if withhold.is_some() && group.is_none() {
        return Err(Failure::usage("--withhold requires --group"));
    }
    if group.is_some() && group == withhold {
        return Err(Failure::usage(
            "--group and --withhold must name different pairs",
        ));
    }
    if group.is_some() && source_dir.is_some() {
        return Err(Failure::usage(
            "--group and --source-dir are mutually exclusive",
        ));
    }
    let request = CodeRepairOptions {
        after,
        ranges,
        group,
        withhold,
        source_dir,
    };
    let options = crate::commands::store_options(args)?;
    let report = if reflink {
        Store::repair_code_reflink(Path::new(root), options, code, request)
    } else {
        Store::repair_code(Path::new(root), options, code, request)
    }
    .map_err(fail)?;
    let value = output::to_value(&report)?;
    if args.has("pretty") {
        output::emit_pretty(out, &value)
    } else {
        output::emit(out, &value)
    }
}
