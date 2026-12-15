//! Index maintenance and pinned full-text search.

use std::io::Write;

use qoredb::{BranchCut, Cut, SearchOptions, SearchSelector, Store};
use serde_json::Value;

use crate::args::Args;
use crate::branch;
use crate::commands::{open, parse_selector, read_cut};
use crate::output;
use crate::{Failure, Result, fail};

const MAX_ROWS: usize = 256;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_EXAMINED: usize = 1_000_000;
const MAX_QUERY_BYTES: usize = 4096;

pub fn index(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    branch::reject_main_only(args, "index")?;
    args.reject_unknown(&[
        "limit",
        "cache-bytes",
        "pretty",
        "status",
        "rebuild",
        "time",
        "tier-dir",
        "tier-pool",
        "tier-code",
    ])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let limit = args.optional_u64("limit")?;
    if limit == Some(0) {
        return Err(Failure::usage("--limit must be at least 1"));
    }
    if args.has("status") && (args.has("rebuild") || limit.is_some()) {
        return Err(Failure::usage(
            "--status cannot be combined with --limit or --rebuild",
        ));
    }
    if args.has("time") && args.has("rebuild") {
        return Err(Failure::usage(
            "--time verifies existing entries and cannot be combined with --rebuild",
        ));
    }
    let mut store = open(root, args)?;
    if args.has("time") {
        let progress = if args.has("status") {
            store.time_progress().map_err(fail)?
        } else {
            Some(store.verify_time_index(limit).map_err(fail)?)
        };
        return emit(out, &output::to_value(&progress)?, args.has("pretty"));
    }
    let progress = if args.has("status") {
        store.text_progress().map_err(fail)?
    } else if args.has("rebuild") {
        Some(store.rebuild_text_index(limit).map_err(fail)?)
    } else {
        Some(store.index_text(limit).map_err(fail)?)
    };
    let value = output::to_value(&progress)?;
    emit(out, &value, args.has("pretty"))
}

pub fn search(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "selector",
        "branch",
        "at",
        "cut",
        "after",
        "rows",
        "bytes",
        "examined",
        "scan",
        "envelope",
        "cache-bytes",
        "pretty",
        "tier-dir",
        "tier-pool",
        "tier-code",
    ])?;
    args.reject_extra_positionals(2)?;
    let root = args.arg(0, "ROOT")?;
    let text = args.arg(1, "TEXT")?;
    if text.is_empty() {
        return Err(Failure::usage("TEXT must not be empty"));
    }
    if text.len() > MAX_QUERY_BYTES {
        return Err(Failure::usage(format!(
            "TEXT exceeds {MAX_QUERY_BYTES} bytes"
        )));
    }
    let selector = parse_search_selector(args.value("selector").unwrap_or("latest"))?;
    let options = search_options(args, selector)?;
    let named = branch::selected(args)?;
    if named.is_none() && args.has("envelope") {
        return Err(Failure::usage("unknown flag --envelope"));
    }
    let store = open(root, args)?;
    if let Some(name) = named {
        let cut = branch_search_cut(&store, args, name, &options)?;
        let page = store.branch_search(&cut, text, &options).map_err(fail)?;
        return emit(out, &output::to_value(&page)?, args.has("pretty"));
    }
    let cut = search_cut(&store, args, &options)?;
    let page = store.search(cut, text, &options).map_err(fail)?;
    emit(out, &output::to_value(&page)?, args.has("pretty"))
}

fn emit(out: &mut dyn Write, value: &Value, pretty: bool) -> Result<()> {
    if pretty {
        output::emit_pretty(out, value)
    } else {
        output::emit(out, value)
    }
}

fn search_options(args: &Args, selector: SearchSelector) -> Result<SearchOptions> {
    let mut options = SearchOptions {
        selector,
        scan: args.has("scan"),
        ..SearchOptions::default()
    };
    if let Some(rows) = args.optional_usize("rows")? {
        options.rows = bounded("rows", rows, MAX_ROWS)?;
    }
    if let Some(bytes) = args.optional_usize("bytes")? {
        options.bytes = bounded("bytes", bytes, MAX_BYTES)?;
    }
    if let Some(examined) = args.optional_usize("examined")? {
        options.examined = bounded("examined", examined, MAX_EXAMINED)?;
    }
    if let Some(after) = args.value("after") {
        options.after = Some(after.to_string());
    }
    Ok(options)
}

fn bounded(name: &str, value: usize, maximum: usize) -> Result<usize> {
    if value == 0 || value > maximum {
        return Err(Failure::usage(format!("--{name} must be in 1..={maximum}")));
    }
    Ok(value)
}

/// A resume cursor pins its own cut unless the caller named a cut explicitly,
/// so commits after the first page cannot move the page boundary.
fn search_cut(store: &Store, args: &Args, options: &SearchOptions) -> Result<Cut> {
    let anchored = args.value("cut").is_some() || args.value("at").is_some();
    if let (Some(token), false) = (options.after.as_deref(), anchored) {
        let sequence = qoredb::search_cursor_sequence(token).map_err(fail)?;
        return store.pin(Some(sequence)).map_err(fail);
    }
    read_cut(store, args)
}

fn branch_search_cut(
    store: &Store,
    args: &Args,
    branch: &str,
    options: &SearchOptions,
) -> Result<BranchCut> {
    let anchored = args.value("cut").is_some() || args.value("at").is_some();
    if let (Some(token), false) = (options.after.as_deref(), anchored) {
        let sequence = qoredb::search_cursor_sequence(token).map_err(fail)?;
        return store.branch_pin(branch, Some(sequence)).map_err(fail);
    }
    branch::read_branch_cut(store, args, branch)
}

fn parse_search_selector(raw: &str) -> Result<SearchSelector> {
    if raw == "all" {
        return Ok(SearchSelector::All);
    }
    Ok(SearchSelector::One(parse_selector(raw)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_temporal_aliases_and_all() {
        assert_eq!(parse_search_selector("all").unwrap(), SearchSelector::All);
        assert_eq!(
            parse_search_selector("event_time:-22").unwrap(),
            parse_search_selector("event-time:-22").unwrap(),
        );
    }

    #[test]
    fn refuses_unknown_or_malformed_search_selectors() {
        for raw in [
            "",
            "newest",
            "exact:1",
            "exact:x:1",
            "exact:1:70000",
            "event-time:x",
            "all:1",
            "asOf:1",
        ] {
            assert!(parse_search_selector(raw).is_err(), "{raw:?}");
        }
    }

    #[test]
    fn bounds_search_option_ranges() {
        assert_eq!(bounded("rows", 1, MAX_ROWS).unwrap(), 1);
        assert_eq!(bounded("rows", MAX_ROWS, MAX_ROWS).unwrap(), MAX_ROWS);
        assert!(bounded("rows", 0, MAX_ROWS).is_err());
        assert!(bounded("rows", MAX_ROWS + 1, MAX_ROWS).is_err());
        assert!(bounded("bytes", 0, MAX_BYTES).is_err());
        assert_eq!(bounded("bytes", MAX_BYTES, MAX_BYTES).unwrap(), MAX_BYTES);
        assert!(bounded("bytes", MAX_BYTES + 1, MAX_BYTES).is_err());
        assert!(bounded("examined", 0, MAX_EXAMINED).is_err());
        assert_eq!(
            bounded("examined", MAX_EXAMINED, MAX_EXAMINED).unwrap(),
            MAX_EXAMINED
        );
        assert!(bounded("examined", MAX_EXAMINED + 1, MAX_EXAMINED).is_err());
    }
}
