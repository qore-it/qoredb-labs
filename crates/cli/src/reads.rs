//! Pinned-cut reads on main and named branches.

use std::io::Write;

use serde::Serialize;
use serde_json::json;

use crate::args::Args;
use crate::branch;
use crate::commands::{open, page_limits, parse_selector, read_cut};
use crate::output;
use crate::{Failure, Result, fail};

pub fn pin(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "branch",
        "at",
        "cache-bytes",
        "tier-dir",
        "tier-pool",
        "tier-code",
    ])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let named = branch::selected(args)?;
    let store = open(root, args)?;
    if let Some(name) = named {
        let cut = store
            .branch_pin(name, args.optional_u64("at")?)
            .map_err(fail)?;
        return output::emit(out, &output::to_value(&cut)?);
    }
    let cut = read_cut(&store, args)?;
    let value = json!({
        "store_id": cut.store_id.to_string(),
        "sequence": cut.sequence,
    });
    output::emit(out, &value)
}

pub fn point(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "selector",
        "cut",
        "at",
        "branch",
        "envelope",
        "cache-bytes",
        "pretty",
        "tier-dir",
        "tier-pool",
        "tier-code",
    ])?;
    args.reject_extra_positionals(2)?;
    let root = args.arg(0, "ROOT")?;
    let entity = args.arg(1, "ENTITY")?;
    let selector = parse_selector(args.value("selector").unwrap_or("latest"))?;
    let named = branch::selected(args)?;
    if named.is_none() && args.has("envelope") {
        return Err(Failure::usage("unknown flag --envelope"));
    }
    let store = open(root, args)?;
    if let Some(name) = named {
        let cut = branch::read_branch_cut(&store, args, name)?;
        let version = store.branch_point(&cut, entity, selector).map_err(fail)?;
        let value = json!({
            "cut": output::to_value(&cut)?,
            "version": output::to_value(&version)?,
        });
        return branch::emit(out, args, &value);
    }
    let cut = read_cut(&store, args)?;
    let version = store.point(cut, entity, selector).map_err(fail)?;
    let value = match version {
        Some(version) => output::to_value(&version)?,
        None => serde_json::Value::Null,
    };
    if args.has("pretty") && !value.is_null() {
        output::emit_pretty(out, &value)
    } else {
        output::emit(out, &value)
    }
}

fn after(args: &Args) -> Result<u64> {
    Ok(args.optional_u64("after")?.unwrap_or(0))
}

pub fn history(args: &Args, out: &mut dyn Write, err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "branch",
        "after",
        "rows",
        "bytes",
        "examined",
        "cut",
        "at",
        "cache-bytes",
        "envelope",
        "pretty",
        "tier-dir",
        "tier-pool",
        "tier-code",
    ])?;
    args.reject_extra_positionals(2)?;
    let root = args.arg(0, "ROOT")?;
    let entity = args.arg(1, "ENTITY")?;
    let after = after(args)?;
    let limits = page_limits(args)?;
    let named = branch::selected(args)?;
    if named.is_none() && args.has("pretty") {
        return Err(Failure::usage("unknown flag --pretty"));
    }
    let store = open(root, args)?;
    if let Some(name) = named {
        let cut = branch::read_branch_cut(&store, args, name)?;
        let page = store
            .branch_history(&cut, entity, after, limits)
            .map_err(fail)?;
        return branch::emit(out, args, &output::to_value(&page)?);
    }
    let cut = read_cut(&store, args)?;
    let page = store.history(cut, entity, after, limits).map_err(fail)?;
    emit_page(out, err, &page, args.has("envelope"))
}

pub fn feed(args: &Args, out: &mut dyn Write, err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "branch",
        "after",
        "rows",
        "bytes",
        "examined",
        "cut",
        "at",
        "cache-bytes",
        "envelope",
        "pretty",
        "tier-dir",
        "tier-pool",
        "tier-code",
    ])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let after = after(args)?;
    let limits = page_limits(args)?;
    let named = branch::selected(args)?;
    if named.is_none() && args.has("pretty") {
        return Err(Failure::usage("unknown flag --pretty"));
    }
    let store = open(root, args)?;
    if let Some(name) = named {
        let cut = branch::read_branch_cut(&store, args, name)?;
        let page = store.branch_feed(&cut, after, limits).map_err(fail)?;
        return branch::emit(out, args, &output::to_value(&page)?);
    }
    let cut = read_cut(&store, args)?;
    let page = store.feed(cut, after, limits).map_err(fail)?;
    emit_page(out, err, &page, args.has("envelope"))
}

pub fn range(args: &Args, out: &mut dyn Write, err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "branch",
        "after",
        "rows",
        "bytes",
        "examined",
        "cut",
        "at",
        "cache-bytes",
        "envelope",
        "pretty",
        "tier-dir",
        "tier-pool",
        "tier-code",
    ])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let after = args.value("after");
    let limits = page_limits(args)?;
    let named = branch::selected(args)?;
    if named.is_none() && args.has("pretty") {
        return Err(Failure::usage("unknown flag --pretty"));
    }
    let store = open(root, args)?;
    if let Some(name) = named {
        let cut = branch::read_branch_cut(&store, args, name)?;
        let page = store.branch_range(&cut, after, limits).map_err(fail)?;
        return branch::emit(out, args, &output::to_value(&page)?);
    }
    let cut = read_cut(&store, args)?;
    let page = store.range(cut, after, limits).map_err(fail)?;
    emit_page(out, err, &page, args.has("envelope"))
}

pub fn audit(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "branch",
        "after",
        "rows",
        "bytes",
        "examined",
        "cut",
        "at",
        "envelope",
        "cache-bytes",
        "pretty",
        "tier-dir",
        "tier-pool",
        "tier-code",
    ])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let after = after(args)?;
    let limits = page_limits(args)?;
    let named = branch::selected(args)?;
    if named.is_none() && args.has("envelope") {
        return Err(Failure::usage("unknown flag --envelope"));
    }
    let store = open(root, args)?;
    if let Some(name) = named {
        let cut = branch::read_branch_cut(&store, args, name)?;
        let page = store.branch_audit(&cut, after, limits).map_err(fail)?;
        return branch::emit(out, args, &output::to_value(&page)?);
    }
    let cut = read_cut(&store, args)?;
    let page = store.audit_page(cut, after, limits).map_err(fail)?;
    let value = output::to_value(&page)?;
    if args.has("pretty") {
        output::emit_pretty(out, &value)
    } else {
        output::emit(out, &value)
    }
}

/// NDJSON items with a page summary on stderr, or one page object with
/// `--envelope`. Main keeps this wire format; branch pages always serialize
/// the engine's page object.
pub(crate) fn emit_page<T, N>(
    out: &mut dyn Write,
    err: &mut dyn Write,
    page: &qoredb::Page<T, N>,
    envelope: bool,
) -> Result<()>
where
    T: Serialize,
    N: Serialize,
{
    if envelope {
        let items = page
            .items
            .iter()
            .map(output::to_value)
            .collect::<Result<Vec<_>>>()?;
        let value = json!({
            "items": items,
            "next": output::to_value(&page.next)?,
            "examined": page.examined,
        });
        output::emit(out, &value)
    } else {
        for item in &page.items {
            let value = output::to_value(item)?;
            output::emit(out, &value)?;
        }
        let meta = json!({
            "rows": page.items.len(),
            "next": output::to_value(&page.next)?,
            "examined": page.examined,
        });
        output::progress(err, &meta);
        Ok(())
    }
}
