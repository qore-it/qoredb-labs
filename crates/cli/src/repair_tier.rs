//! Explicit offline repair of the external prefix and its mirror.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use qoredb::Store;

use crate::args::Args;
use crate::output;
use crate::{Failure, Result, fail};

const DEFAULT_RANGES: usize = 32;
const MAX_RANGES: usize = 256;

fn directory(args: &Args, name: &str) -> Result<PathBuf> {
    match args.value(name) {
        None => Err(Failure::usage(format!("--{name} DIR is required"))),
        Some("") => Err(Failure::usage(format!("--{name} must not be empty"))),
        Some(dir) => Ok(PathBuf::from(dir)),
    }
}

pub(crate) fn separate(root: &str, tier: &Path, mirror: &Path) -> Result<()> {
    let real = |name: &str, path: &Path| {
        if !fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
            return Err(Failure::usage(format!(
                "{name} must be an existing real directory"
            )));
        }
        fs::canonicalize(path).map_err(fail)
    };
    let (store, primary, secondary) = (
        real("ROOT", Path::new(root))?,
        real("--tier-dir", tier)?,
        real("--mirror-dir", mirror)?,
    );
    let overlaps = |a: &Path, b: &Path| a.starts_with(b) || b.starts_with(a);
    if overlaps(&store, &primary) || overlaps(&store, &secondary) || overlaps(&primary, &secondary)
    {
        return Err(Failure::usage(
            "ROOT, --tier-dir and --mirror-dir must be separate directories",
        ));
    }
    Ok(())
}

pub fn run(args: &Args, out: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "tier-dir",
        "mirror-dir",
        "after",
        "ranges",
        "cache-bytes",
        "pretty",
    ])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let tier = directory(args, "tier-dir")?;
    let mirror = directory(args, "mirror-dir")?;
    separate(root, &tier, &mirror)?;
    let after = args.optional_u64("after")?.unwrap_or(0);
    let ranges = args.optional_usize("ranges")?.unwrap_or(DEFAULT_RANGES);
    if !(1..=MAX_RANGES).contains(&ranges) {
        return Err(Failure::usage(format!("--ranges must be 1..={MAX_RANGES}")));
    }
    let report = Store::repair_tier(
        Path::new(root),
        crate::commands::store_options(args)?,
        &tier,
        &mirror,
        after,
        ranges,
    )
    .map_err(fail)?;
    let value = output::to_value(&report)?;
    if args.has("pretty") {
        output::emit_pretty(out, &value)
    } else {
        output::emit(out, &value)
    }
}
