//! Operator commands: creation, status, pinned-cut acquisition, point/history/
//! feed/range reads, and offline backup/verify/restore.

use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use qoredb::{Cut, PageLimits, RecoveryMode, Selector, Store, StoreId, StoreOptions, VersionId};
use serde::Serialize;
use serde_json::{Value, json};

use crate::args::Args;
use crate::output;
use crate::{Failure, Result, fail};

pub fn store_options(args: &Args) -> Result<StoreOptions> {
    let mut options = StoreOptions::default();
    if let Some(bytes) = args.optional_usize("cache-bytes")? {
        options.cache_bytes = bytes;
    }
    Ok(options)
}

/// Optional recovery mode for creation. Absent means the engine default (Scan).
pub(crate) fn recovery_mode(args: &Args) -> Result<Option<RecoveryMode>> {
    let mode = match args.value("recovery-mode") {
        None => None,
        Some("scan") => Some(RecoveryMode::Scan),
        Some("allocator-snapshot") | Some("allocator_snapshot") => {
            Some(RecoveryMode::AllocatorSnapshot)
        }
        Some(other) => {
            return Err(Failure::usage(format!(
                "unknown recovery mode {other:?}; use scan or allocator-snapshot"
            )));
        }
    };
    Ok(mode)
}

pub(crate) fn open(root: &str, args: &Args) -> Result<Store> {
    Store::open_without_full_repair(root, store_options(args)?).map_err(|error| match error {
        qoredb::Error::FullRepairRequired => {
            Failure::new("full store repair is required; run qoredb recover ROOT explicitly")
        }
        error => fail(error),
    })
}

pub(crate) fn read_cut(store: &Store, args: &Args) -> Result<Cut> {
    if let Some(path) = args.value("cut") {
        if args.value("at").is_some() {
            return Err(Failure::usage("--cut and --at are mutually exclusive"));
        }
        let source: Box<dyn Read> = if path == "-" {
            Box::new(std::io::stdin())
        } else {
            Box::new(fs::File::open(path).map_err(fail)?)
        };
        let mut bytes = Vec::new();
        source.take(1025).read_to_end(&mut bytes).map_err(fail)?;
        if bytes.len() > 1024 {
            return Err(Failure::new("cut document exceeds 1024 bytes"));
        }
        return parse_cut(&bytes);
    }
    let at = args.optional_u64("at")?;
    store.pin(at).map_err(fail)
}

fn parse_cut(bytes: &[u8]) -> Result<Cut> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| Failure::new(format!("cut is not valid JSON: {error}")))?;
    let sequence = value
        .get("sequence")
        .and_then(Value::as_u64)
        .ok_or_else(|| Failure::new("cut is missing a sequence"))?;
    let store_id = match value.get("store_id") {
        Some(Value::String(text)) => parse_hex16(text)
            .ok_or_else(|| Failure::new("cut store_id is not 32 hex characters"))?,
        Some(Value::Array(items)) => {
            let mut bytes = [0u8; 16];
            if items.len() != bytes.len() {
                return Err(Failure::new("cut store_id must contain 16 bytes"));
            }
            for (slot, item) in bytes.iter_mut().zip(items) {
                *slot = item
                    .as_u64()
                    .filter(|byte| *byte <= u64::from(u8::MAX))
                    .ok_or_else(|| Failure::new("cut store_id bytes must be 0..=255"))?
                    as u8;
            }
            bytes
        }
        _ => return Err(Failure::new("cut is missing a store_id")),
    };
    Ok(Cut {
        store_id: StoreId(store_id),
        sequence,
    })
}

fn parse_hex16(text: &str) -> Option<[u8; 16]> {
    if text.len() != 32 || !text.is_ascii() {
        return None;
    }
    let mut bytes = [0u8; 16];
    for (index, slot) in bytes.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}

fn page_limits(args: &Args) -> Result<PageLimits> {
    let mut limits = PageLimits::default();
    if let Some(rows) = args.optional_usize("rows")? {
        if rows == 0 {
            return Err(Failure::usage("--rows must be at least 1"));
        }
        limits.rows = rows;
    }
    if let Some(bytes) = args.optional_usize("bytes")? {
        limits.bytes = bytes;
    }
    if let Some(examined) = args.optional_usize("examined")? {
        limits.examined = examined;
    }
    Ok(limits)
}

pub(crate) fn parse_selector(raw: &str) -> Result<Selector> {
    match raw {
        "latest" => Ok(Selector::Latest),
        "oldest" => Ok(Selector::Oldest),
        other => {
            if let Some(rest) = other.strip_prefix("exact:") {
                let (transaction, ordinal) = rest.split_once(':').ok_or_else(|| {
                    Failure::usage("selector exact expects exact:<transaction>:<ordinal>")
                })?;
                let transaction = transaction
                    .parse::<u64>()
                    .map_err(|_| Failure::usage("selector exact: invalid transaction"))?;
                let ordinal = ordinal
                    .parse::<u16>()
                    .map_err(|_| Failure::usage("selector exact: invalid ordinal"))?;
                Ok(Selector::Exact(VersionId {
                    transaction,
                    ordinal,
                }))
            } else if let Some(rest) = other
                .strip_prefix("event-time:")
                .or_else(|| other.strip_prefix("event_time:"))
            {
                let time = rest
                    .parse::<i64>()
                    .map_err(|_| Failure::usage("selector event-time: invalid time"))?;
                Ok(Selector::EventTime(time))
            } else {
                Err(Failure::usage(format!(
                    "unknown selector {raw:?}; use latest, oldest, exact:T:O, or event-time:EPOCH"
                )))
            }
        }
    }
}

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

pub fn init(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["cache-bytes", "recovery-mode", "pretty"])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let options = store_options(args)?;
    let store = match recovery_mode(args)? {
        Some(mode) => Store::create_with_recovery(root, options, mode),
        None => Store::create(root, options),
    }
    .map_err(fail)?;
    let info = store.info().map_err(fail)?;
    let value = json!({"root": root, "info": output::to_value(&info)?});
    if args.has("pretty") {
        output::emit_pretty(out, &value)
    } else {
        output::emit(out, &value)
    }
}

pub fn status(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["cache-bytes", "pretty"])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let store = open(root, args)?;
    let info = store.info().map_err(fail)?;
    let value = output::to_value(&info)?;
    if args.has("pretty") {
        output::emit_pretty(out, &value)
    } else {
        output::emit(out, &value)
    }
}

pub fn recover(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["cache-bytes", "pretty"])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let (store, observation) = Store::open_observed(root, store_options(args)?).map_err(fail)?;
    let info = store.info().map_err(fail)?;
    drop(store);
    let value = json!({
        "info": info,
        "open": observation,
        "full_audit": false,
    });
    if args.has("pretty") {
        output::emit_pretty(out, &value)
    } else {
        output::emit(out, &value)
    }
}

pub fn pin(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["at", "cache-bytes"])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let store = open(root, args)?;
    let cut = read_cut(&store, args)?;
    let value = json!({
        "store_id": cut.store_id.to_string(),
        "sequence": cut.sequence,
    });
    output::emit(out, &value)
}

pub fn point(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["selector", "cut", "at", "cache-bytes", "pretty"])?;
    args.reject_extra_positionals(2)?;
    let root = args.arg(0, "ROOT")?;
    let entity = args.arg(1, "ENTITY")?;
    let selector = parse_selector(args.value("selector").unwrap_or("latest"))?;
    let store = open(root, args)?;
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

pub fn history(args: &Args, out: &mut dyn Write, err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "after",
        "rows",
        "bytes",
        "examined",
        "cut",
        "at",
        "cache-bytes",
        "envelope",
    ])?;
    args.reject_extra_positionals(2)?;
    let root = args.arg(0, "ROOT")?;
    let entity = args.arg(1, "ENTITY")?;
    let after = args.optional_u64("after")?.unwrap_or(0);
    let limits = page_limits(args)?;
    let store = open(root, args)?;
    let cut = read_cut(&store, args)?;
    let page = store.history(cut, entity, after, limits).map_err(fail)?;
    emit_page(out, err, &page, args.has("envelope"))
}

pub fn feed(args: &Args, out: &mut dyn Write, err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "after",
        "rows",
        "bytes",
        "examined",
        "cut",
        "at",
        "cache-bytes",
        "envelope",
    ])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let after = args.optional_u64("after")?.unwrap_or(0);
    let limits = page_limits(args)?;
    let store = open(root, args)?;
    let cut = read_cut(&store, args)?;
    let page = store.feed(cut, after, limits).map_err(fail)?;
    emit_page(out, err, &page, args.has("envelope"))
}

pub fn range(args: &Args, out: &mut dyn Write, err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "after",
        "rows",
        "bytes",
        "examined",
        "cut",
        "at",
        "cache-bytes",
        "envelope",
    ])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let after = args.value("after");
    let limits = page_limits(args)?;
    let store = open(root, args)?;
    let cut = read_cut(&store, args)?;
    let page = store.range(cut, after, limits).map_err(fail)?;
    emit_page(out, err, &page, args.has("envelope"))
}

pub fn audit(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "after",
        "rows",
        "bytes",
        "examined",
        "cut",
        "at",
        "cache-bytes",
        "pretty",
    ])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let after = args.optional_u64("after")?.unwrap_or(0);
    let limits = page_limits(args)?;
    let store = open(root, args)?;
    let cut = read_cut(&store, args)?;
    let page = store.audit_page(cut, after, limits).map_err(fail)?;
    let value = output::to_value(&page)?;
    if args.has("pretty") {
        output::emit_pretty(out, &value)
    } else {
        output::emit(out, &value)
    }
}

fn backup_options(args: &Args) -> Result<qoredb::backup::BackupOptions> {
    let mut options = qoredb::backup::BackupOptions::default();
    if let Some(max_bytes) = args.optional_u64("max-bytes")? {
        options.max_bytes = max_bytes;
    }
    Ok(options)
}

pub fn backup(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["max-bytes", "pretty"])?;
    args.reject_extra_positionals(2)?;
    let source = args.arg(0, "SOURCE")?;
    let destination = args.arg(1, "DESTINATION")?;
    let report = qoredb::backup::backup(
        Path::new(source),
        Path::new(destination),
        backup_options(args)?,
    )
    .map_err(fail)?;
    let value = output::to_value(&report)?;
    if args.has("pretty") {
        output::emit_pretty(out, &value)
    } else {
        output::emit(out, &value)
    }
}

pub fn verify(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["max-bytes", "pretty"])?;
    args.reject_extra_positionals(1)?;
    let package = args.arg(0, "PACKAGE")?;
    let report = qoredb::backup::verify(Path::new(package), backup_options(args)?).map_err(fail)?;
    let value = output::to_value(&report)?;
    if args.has("pretty") {
        output::emit_pretty(out, &value)
    } else {
        output::emit(out, &value)
    }
}

pub fn restore(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["max-bytes", "pretty"])?;
    args.reject_extra_positionals(2)?;
    let package = args.arg(0, "PACKAGE")?;
    let destination = args.arg(1, "DESTINATION")?;
    let report = qoredb::backup::restore(
        Path::new(package),
        Path::new(destination),
        backup_options(args)?,
    )
    .map_err(fail)?;
    let value = output::to_value(&report)?;
    if args.has("pretty") {
        output::emit_pretty(out, &value)
    } else {
        output::emit(out, &value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pin_hex_and_engine_cut_encodings() {
        let hex =
            parse_cut(br#"{"store_id":"000102030405060708090a0b0c0d0e0f","sequence":7}"#).unwrap();
        assert_eq!(hex.sequence, 7);
        assert_eq!(hex.store_id.to_string(), "000102030405060708090a0b0c0d0e0f");

        let array =
            parse_cut(br#"{"store_id":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15],"sequence":3}"#)
                .unwrap();
        assert_eq!(array.store_id, hex.store_id);
        assert_eq!(array.sequence, 3);
    }

    #[test]
    fn rejects_malformed_cuts() {
        assert!(parse_cut(br#"{"sequence":1}"#).is_err());
        assert!(parse_cut(br#"{"store_id":"zz","sequence":1}"#).is_err());
        assert!(parse_cut(br#"{"store_id":[1,2,3],"sequence":1}"#).is_err());
        assert!(
            parse_cut(br#"{"store_id":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,300],"sequence":1}"#)
                .is_err()
        );
    }
}
