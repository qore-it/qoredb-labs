//! Explicit offline repair of the rotated triple pool.

use std::io::Write;
use std::path::Path;

use qoredb::{PoolRepairOptions, Store};

use crate::args::Args;
use crate::output;
use crate::{Failure, Result, fail};

const DEFAULT_RANGES: usize = 32;
const MAX_RANGES: usize = 256;

fn source_dir(args: &Args) -> Result<Option<&Path>> {
    match args.value("source-dir") {
        None => Ok(None),
        Some("") => Err(Failure::usage("--source-dir must not be empty")),
        Some(dir) => Ok(Some(Path::new(dir))),
    }
}

pub fn run(args: &Args, out: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "tier-pool",
        "member",
        "source-dir",
        "after",
        "ranges",
        "cache-bytes",
        "pretty",
    ])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let pool = crate::commands::tier_pool(args)?
        .ok_or_else(|| Failure::usage("--tier-pool DIR is required"))?;
    let after = args.strict_u64("after")?.unwrap_or(0);
    let ranges = args.strict_usize("ranges")?.unwrap_or(DEFAULT_RANGES);
    if !(1..=MAX_RANGES).contains(&ranges) {
        return Err(Failure::usage(format!("--ranges must be 1..={MAX_RANGES}")));
    }
    let member = match args.strict_u64("member")? {
        Some(slot @ 0..=7) => Some(slot as u8),
        Some(_) => return Err(Failure::usage("--member must be a slot index 0..=7")),
        None => None,
    };
    let source_dir = source_dir(args)?;
    if member.is_some() && source_dir.is_some() {
        return Err(Failure::usage(
            "--member and --source-dir are mutually exclusive",
        ));
    }
    let request = PoolRepairOptions {
        after,
        ranges,
        member,
        source_dir,
    };
    let report = Store::repair_pool(
        Path::new(root),
        crate::commands::store_options(args)?,
        pool,
        request,
    )
    .map_err(fail)?;
    let value = output::to_value(&report)?;
    if args.has("pretty") {
        output::emit_pretty(out, &value)
    } else {
        output::emit(out, &value)
    }
}
