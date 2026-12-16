//! Operator commands: creation, status, pinned-cut acquisition, and offline
//! backup/verify/restore.

use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use qoredb::{Cut, PageLimits, RecoveryMode, Selector, Store, StoreId, StoreOptions, VersionId};
use serde::Deserialize;
use serde_json::json;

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

pub(crate) fn open_error(error: qoredb::Error) -> Failure {
    match error {
        qoredb::Error::FullRepairRequired => {
            Failure::new("full store repair is required; run qoredb recover ROOT explicitly")
        }
        error => fail(error),
    }
}

/// External tier directory for an existing store. A store whose sealed ranges
/// live outside ROOT needs it; the engine refuses otherwise.
pub(crate) fn tier_dir(args: &Args) -> Result<Option<&Path>> {
    match args.value("tier-dir") {
        None => Ok(None),
        Some("") => Err(Failure::usage("--tier-dir must not be empty")),
        Some(dir) => Ok(Some(Path::new(dir))),
    }
}

/// Rotated triple pool root for the same attachment. It holds the existing
/// real slot directories slot-0..slot-7; the engine refuses otherwise.
pub(crate) fn tier_pool(args: &Args) -> Result<Option<&Path>> {
    match args.value("tier-pool") {
        None => Ok(None),
        Some("") => Err(Failure::usage("--tier-pool must not be empty")),
        Some(dir) => Ok(Some(Path::new(dir))),
    }
}

/// Systematic (4,2) coded pool root for the same attachment. It holds the
/// existing real slot directories slot-0..slot-7, one shard per pair; the
/// engine refuses anything else.
pub(crate) fn tier_code(args: &Args) -> Result<Option<&Path>> {
    match args.value("tier-code") {
        None => Ok(None),
        Some("") => Err(Failure::usage("--tier-code must not be empty")),
        Some(dir) => Ok(Some(Path::new(dir))),
    }
}

/// Where sealed ranges live for this invocation. `--tier-dir` is the single
/// strict directory; `--tier-pool` holds the rotated triple and `--tier-code`
/// the systematic (4,2) shard pool. Exactly one may be given.
#[derive(Clone, Copy)]
pub(crate) enum Attachment<'a> {
    Local,
    Tier(&'a Path),
    Pool(&'a Path),
    Code(&'a Path),
}

pub(crate) fn attachment(args: &Args) -> Result<Attachment<'_>> {
    let (tier, pool, code) = (tier_dir(args)?, tier_pool(args)?, tier_code(args)?);
    let chosen =
        usize::from(tier.is_some()) + usize::from(pool.is_some()) + usize::from(code.is_some());
    if chosen > 1 {
        return Err(Failure::usage(
            "--tier-dir, --tier-pool and --tier-code are mutually exclusive",
        ));
    }
    match (tier, pool, code) {
        (Some(dir), _, _) => Ok(Attachment::Tier(dir)),
        (_, Some(dir), _) => Ok(Attachment::Pool(dir)),
        (_, _, Some(dir)) => Ok(Attachment::Code(dir)),
        (None, None, None) => Ok(Attachment::Local),
    }
}

pub(crate) fn open(root: &str, args: &Args) -> Result<Store> {
    let options = store_options(args)?;
    match attachment(args)? {
        Attachment::Local => Store::open_without_full_repair(root, options),
        Attachment::Tier(dir) => Store::open_without_full_repair_bound(root, options, Some(dir)),
        Attachment::Pool(dir) => Store::open_without_full_repair_pool(root, options, dir),
        Attachment::Code(dir) => Store::open_without_full_repair_code(root, options, dir),
    }
    .map_err(open_error)
}

pub(crate) fn try_open(root: &str, args: &Args) -> Result<Option<Store>> {
    let options = store_options(args)?;
    match attachment(args)? {
        Attachment::Local => Store::try_open_without_full_repair(root, options),
        Attachment::Tier(dir) => {
            Store::try_open_without_full_repair_bound(root, options, Some(dir))
        }
        Attachment::Pool(dir) => Store::try_open_without_full_repair_pool(root, options, dir),
        Attachment::Code(dir) => Store::try_open_without_full_repair_code(root, options, dir),
    }
    .map_err(open_error)
}

pub(crate) fn open_observed(root: &str, args: &Args) -> Result<(Store, qoredb::OpenObservation)> {
    let options = store_options(args)?;
    match attachment(args)? {
        Attachment::Local => Store::open_observed(root, options),
        Attachment::Tier(dir) => Store::open_observed_bound(root, options, Some(dir)),
        Attachment::Pool(dir) => Store::open_observed_pool(root, options, dir),
        Attachment::Code(dir) => Store::open_observed_code(root, options, dir),
    }
    .map_err(fail)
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
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Pin {
        store_id: Identity,
        sequence: u64,
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Identity {
        Hex(String),
        Array([u8; 16]),
    }
    let value: Pin = serde_json::from_slice(bytes)
        .map_err(|error| Failure::new(format!("cut is not valid JSON: {error}")))?;
    let store_id = match value.store_id {
        Identity::Hex(text) => parse_hex16(&text)
            .ok_or_else(|| Failure::new("cut store_id is not 32 hex characters"))?,
        Identity::Array(bytes) => bytes,
    };
    Ok(Cut {
        store_id: StoreId(store_id),
        sequence: value.sequence,
    })
}

pub(crate) fn parse_hex16(text: &str) -> Option<[u8; 16]> {
    if text.len() != 32 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = [0u8; 16];
    for (index, slot) in bytes.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}

pub(crate) fn page_limits(args: &Args) -> Result<PageLimits> {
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
    args.reject_unknown(&[
        "cache-bytes",
        "pretty",
        "partitions",
        "tier",
        "tier-dir",
        "tier-pool",
        "tier-code",
        "frame-index",
        "code-layout",
        "extent-layout",
    ])?;
    args.reject_extra_positionals(1)?;
    let layouts = [
        "tier",
        "partitions",
        "frame-index",
        "code-layout",
        "extent-layout",
    ]
    .into_iter()
    .filter(|name| args.has(name))
    .count();
    if layouts > 1 {
        return Err(Failure::usage(
            "--tier, --partitions, --frame-index, --code-layout and --extent-layout are mutually \
             exclusive",
        ));
    }
    let root = args.arg(0, "ROOT")?;
    let attachment = attachment(args)?;
    if args.has("code-layout") && !matches!(attachment, Attachment::Code(_)) {
        return Err(Failure::usage("--code-layout requires --tier-code"));
    }
    if args.has("extent-layout") && !matches!(attachment, Attachment::Code(_)) {
        return Err(Failure::usage("--extent-layout requires --tier-code"));
    }
    let store = open(root, args)?;
    let value = if args.has("tier") {
        match attachment {
            Attachment::Pool(_) => output::to_value(&store.tier_pool().map_err(fail)?)?,
            Attachment::Code(_) => output::to_value(&store.tier_code().map_err(fail)?)?,
            Attachment::Local | Attachment::Tier(_) => {
                output::to_value(&store.tier().map_err(fail)?)?
            }
        }
    } else if args.has("partitions") {
        output::to_value(&store.partitions().map_err(fail)?)?
    } else if args.has("frame-index") {
        output::to_value(&store.frame_index().map_err(fail)?)?
    } else if args.has("code-layout") {
        output::to_value(&store.code_placement().map_err(fail)?)?
    } else if args.has("extent-layout") {
        output::to_value(&store.code_extents().map_err(fail)?)?
    } else {
        output::to_value(&store.info().map_err(fail)?)?
    };
    if args.has("pretty") {
        output::emit_pretty(out, &value)
    } else {
        output::emit(out, &value)
    }
}

pub fn recover(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&[
        "cache-bytes",
        "pretty",
        "tier-dir",
        "tier-pool",
        "tier-code",
    ])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let (store, observation) = open_observed(root, args)?;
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

fn backup_options(args: &Args) -> Result<qoredb::backup::BackupOptions> {
    let mut options = qoredb::backup::BackupOptions::default();
    if let Some(max_bytes) = args.optional_u64("max-bytes")? {
        options.max_bytes = max_bytes;
    }
    Ok(options)
}

pub fn backup(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["max-bytes", "pretty", "tier-dir", "tier-pool", "tier-code"])?;
    args.reject_extra_positionals(2)?;
    let source = args.arg(0, "SOURCE")?;
    let destination = args.arg(1, "DESTINATION")?;
    let options = backup_options(args)?;
    let report = match attachment(args)? {
        Attachment::Pool(pool) => {
            qoredb::backup::backup_pool(Path::new(source), Path::new(destination), options, pool)
        }
        Attachment::Code(code) => {
            qoredb::backup::backup_code(Path::new(source), Path::new(destination), options, code)
        }
        Attachment::Local | Attachment::Tier(_) => qoredb::backup::backup_bound(
            Path::new(source),
            Path::new(destination),
            options,
            tier_dir(args)?,
        ),
    }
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
        assert!(
            parse_cut(
                br#"{"store_id":"000102030405060708090a0b0c0d0e0f","sequence":0,"sequence":1}"#
            )
            .is_err()
        );
        assert!(
            parse_cut(br#"{"store_id":"+00102030405060708090a0b0c0d0e0f","sequence":0}"#).is_err()
        );
        assert!(parse_cut(br#"{"sequence":1}"#).is_err());
        assert!(parse_cut(br#"{"store_id":"zz","sequence":1}"#).is_err());
        assert!(parse_cut(br#"{"store_id":[1,2,3],"sequence":1}"#).is_err());
        assert!(
            parse_cut(br#"{"store_id":[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,300],"sequence":1}"#)
                .is_err()
        );
    }
}
