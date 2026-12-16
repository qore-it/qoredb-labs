//! Opt-in coded policy flags: placement, grouped extents and the parallel scrub.
//! Each one is chosen before the first transfer and inherited when omitted.

use qoredb::CodePlacement;

use crate::args::Args;
use crate::commands;
use crate::{Failure, Result};

/// Opt-in coded placement. There is no writable "off" spelling: omitting the
/// flag inherits the committed placement and never activates a new one.
pub fn placement(args: &Args) -> Result<Option<CodePlacement>> {
    let Some(raw) = args.value("code-placement") else {
        return Ok(None);
    };
    let mode = match raw {
        "digest" => CodePlacement::Digest,
        "cycle" => CodePlacement::Cycle,
        "balanced" => CodePlacement::Balanced,
        "online" => CodePlacement::Online,
        "window" => CodePlacement::Window,
        other => {
            // The v20 checker matches the original three-mode diagnostic, so it
            // stays the leading sentence and only the family is qualified.
            return Err(Failure::usage(format!(
                "--code-placement must be digest, cycle or balanced, got {other:?}; \
                 those three are the original placement family and online or window are also accepted"
            )));
        }
    };
    if commands::tier_code(args)?.is_none() {
        return Err(Failure::usage("--code-placement requires --tier-code"));
    }
    Ok(Some(mode))
}

pub fn placement_label(mode: &CodePlacement) -> &'static str {
    match mode {
        CodePlacement::Digest => "digest",
        CodePlacement::Cycle => "cycle",
        CodePlacement::Balanced => "balanced",
        CodePlacement::Online => "online",
        CodePlacement::Window => "window",
    }
}

/// Opt-in automatic scrub of the immutable coded prefix. Omitting the flags
/// leaves the prefix untouched, as before.
pub struct Scrub {
    pub interval_ms: u64,
    pub batch: usize,
    pub lanes: usize,
}

pub fn scrub(args: &Args, code: bool) -> Result<Option<Scrub>> {
    let batch = args.optional_usize("code-scrub-batch")?;
    let lanes = args.optional_usize("code-scrub-lanes")?;
    let Some(interval_ms) = args.optional_u64("code-scrub-ms")? else {
        if batch.is_some() || lanes.is_some() {
            return Err(Failure::usage(
                "--code-scrub-batch and --code-scrub-lanes require an explicit --code-scrub-ms",
            ));
        }
        return Ok(None);
    };
    if !code {
        return Err(Failure::usage("--code-scrub-ms requires --tier-code"));
    }
    if !(1..=60_000).contains(&interval_ms) {
        return Err(Failure::usage("--code-scrub-ms must be 1..=60000"));
    }
    let batch = batch.unwrap_or(1);
    if !(1..=256).contains(&batch) {
        return Err(Failure::usage("--code-scrub-batch must be 1..=256"));
    }
    let lanes = lanes.unwrap_or(1);
    if !(1..=8).contains(&lanes) {
        return Err(Failure::usage("--code-scrub-lanes must be 1..=8"));
    }
    if lanes > batch {
        return Err(Failure::usage(
            "--code-scrub-lanes must not exceed --code-scrub-batch",
        ));
    }
    Ok(Some(Scrub {
        interval_ms,
        batch,
        lanes,
    }))
}

/// Opt-in grouped extent files. Omitting the flag inherits the committed or
/// default layout and never installs a new one.
pub fn extent_width(args: &Args, code: bool) -> Result<Option<usize>> {
    let Some(width) = args.optional_usize("code-extent-ranges")? else {
        return Ok(None);
    };
    if !code {
        return Err(Failure::usage("--code-extent-ranges requires --tier-code"));
    }
    if !(2..=256).contains(&width) {
        return Err(Failure::usage("--code-extent-ranges must be 2..=256"));
    }
    Ok(Some(width))
}
