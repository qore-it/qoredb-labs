//! Explicit offline repair of the rotated triple pool.

use std::io::Write;
use std::path::Path;

use qoredb::{PoolRepairOptions, Store};

use crate::args::Args;
use crate::output;
use crate::{Failure, Result, fail};

const DEFAULT_RANGES: usize = 32;
const MAX_RANGES: usize = 256;
const DONOR_SLOTS: usize = 8;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Donors {
    First,
    Balanced,
}

fn donors(args: &Args) -> Result<Donors> {
    match args.value("donors") {
        None | Some("first") => Ok(Donors::First),
        Some("balanced") => Ok(Donors::Balanced),
        Some(other) => Err(Failure::usage(format!(
            "--donors must be first or balanced, got {other:?}"
        ))),
    }
}

fn donor_load(args: &Args) -> Result<[u64; DONOR_SLOTS]> {
    let Some(raw) = args.value("donor-load") else {
        return Ok([0; DONOR_SLOTS]);
    };
    let parts: Vec<&str> = raw.split(',').collect();
    if parts.len() != DONOR_SLOTS {
        return Err(Failure::usage(
            "--donor-load must be exactly 8 comma-separated nonnegative decimal integers",
        ));
    }
    let mut load = [0u64; DONOR_SLOTS];
    for (index, part) in parts.iter().enumerate() {
        if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(Failure::usage(format!(
                "--donor-load slot {index} is not a nonnegative decimal integer: {part:?}"
            )));
        }
        load[index] = part.parse::<u64>().map_err(|_| {
            Failure::usage(format!(
                "--donor-load slot {index} is not a nonnegative decimal integer: {part:?}"
            ))
        })?;
    }
    Ok(load)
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
        "tier-pool",
        "member",
        "source-dir",
        "donors",
        "donor-load",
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
    let donors = donors(args)?;
    if args.has("donors") && member.is_none() {
        return Err(Failure::usage("--donors requires --member"));
    }
    if args.has("donor-load") && (!args.has("donors") || donors != Donors::Balanced) {
        return Err(Failure::usage(
            "--donor-load requires an explicit --donors balanced",
        ));
    }
    let load = donor_load(args)?;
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
    let options = crate::commands::store_options(args)?;
    let value = match donors {
        Donors::First => output::to_value(
            &Store::repair_pool(Path::new(root), options, pool, request).map_err(fail)?,
        )?,
        Donors::Balanced => output::to_value(
            &Store::repair_pool_balanced(Path::new(root), options, pool, request, load)
                .map_err(fail)?,
        )?,
    };
    if args.has("pretty") {
        output::emit_pretty(out, &value)
    } else {
        output::emit(out, &value)
    }
}
