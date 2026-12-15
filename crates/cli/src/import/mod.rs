//! Resumable, verified chunk import.
//!
//! `qoredb import ROOT MANIFEST CURSOR_DIR [--start] [--limit N]`
//!
//! Each declared chunk is copied into a private spool while its exact size and
//! SHA-256 are verified; only the verified copy is parsed. Completed chunks are
//! never re-read. Progress is checkpointed in a locked private cursor directory
//! outside the store and source trees, and only after the engine returned a
//! durable receipt.

mod cursor;
mod identity;
mod manifest;
mod reconcile;
mod report;
mod session;
mod spool;

use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

use qoredb::{Error, Store, StoreInfo, StoreOptions};

use crate::args::Args;
use crate::branch;
use crate::commands;
use crate::ingest;
use crate::output;
use crate::{Failure, Result};

use cursor::{Cursor, CursorDir};
use identity::{last_receipt_at, validate_cursor};
use manifest::Manifest;
use report::Report;
use session::Session;

pub const CHECKPOINT_BYTES: u64 = 1024 * 1024;
pub const CHECKPOINT_LINES: u64 = 1024;
pub const MAX_REPLAY_TRANSACTIONS: u64 = 4096;
pub const MAX_LINE_BYTES: usize = ingest::MAX_LINE_BYTES;

#[derive(Debug)]
pub(crate) struct Stop {
    pub class: &'static str,
    pub message: String,
}

impl Stop {
    pub fn new(class: &'static str, message: impl Into<String>) -> Self {
        Self {
            class,
            message: message.into(),
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Mode {
    Start,
    Resume,
}

pub fn run(args: &Args, out: &mut dyn Write, err: &mut dyn Write) -> Result<()> {
    branch::reject_main_only(args, "import")?;
    args.reject_unknown(&["start", "limit", "tier-dir", "tier-pool", "tier-code"])?;
    args.reject_extra_positionals(3)?;
    let root = args.arg(0, "ROOT")?;
    let manifest_path = args.arg(1, "MANIFEST")?;
    let cursor_path = args.arg(2, "CURSOR_DIR")?;
    let limit = match args.optional_u64("limit")? {
        Some(0) => return Err(Failure::usage("--limit must be at least 1")),
        limit => limit,
    };
    let start = args.has("start");
    let attachment = commands::attachment(args)?;
    let started = Instant::now();
    let mut report = Report::new(root, manifest_path, cursor_path, start, limit);
    let outcome = execute(
        root,
        manifest_path,
        cursor_path,
        attachment,
        &mut report,
        err,
    );
    report.elapsed = started.elapsed();
    if let Err(stop) = &outcome {
        report.refuse(stop.class, &stop.message);
    }
    output::emit(out, &report.json())?;
    match outcome {
        Ok(()) => Ok(()),
        Err(stop) => Err(Failure::new(format!("{}: {}", stop.class, stop.message))),
    }
}

fn execute(
    root: &str,
    manifest_path: &str,
    cursor_path: &str,
    attachment: commands::Attachment<'_>,
    report: &mut Report,
    err: &mut dyn Write,
) -> std::result::Result<(), Stop> {
    let start = report.start;
    let limit = report.limit;
    let manifest = manifest::read(manifest_path)?;
    report.namespace = Some(manifest.namespace.clone());
    report.manifest_sha256 = Some(manifest.raw_sha256.clone());
    report.manifest_bytes = Some(manifest.raw_bytes);
    report.source_dir = Some(manifest.source_dir_path.clone());
    report.chunks_total = manifest.chunks.len();

    let root_canonical = std::fs::canonicalize(root)
        .map_err(|error| Stop::new("store_unreadable", format!("cannot resolve ROOT: {error}")))?;
    let store = match attachment {
        commands::Attachment::Local => {
            Store::open_without_full_repair(root, StoreOptions::default())
        }
        commands::Attachment::Tier(dir) => {
            Store::open_without_full_repair_bound(root, StoreOptions::default(), Some(dir))
        }
        commands::Attachment::Pool(dir) => {
            Store::open_without_full_repair_pool(root, StoreOptions::default(), dir)
        }
        commands::Attachment::Code(dir) => {
            Store::open_without_full_repair_code(root, StoreOptions::default(), dir)
        }
    }
    .map_err(store_error)?;
    let info = store.info().map_err(store_error)?;
    report.store_id = Some(info.store_id.to_string());
    report.head_before = Some(info.head);
    report.events_before = Some(info.events);
    report.logical_before = Some(info.logical_payload_bytes);

    let source_canonical = PathBuf::from(&manifest.source_dir_path);
    let attachment_dir = match attachment {
        commands::Attachment::Local => None,
        commands::Attachment::Tier(dir)
        | commands::Attachment::Pool(dir)
        | commands::Attachment::Code(dir) => Some(std::fs::canonicalize(dir).map_err(|e| {
            Stop::new(
                "store_unreadable",
                format!("cannot resolve attachment directory: {e}"),
            )
        })?),
    };
    let mut forbidden = vec![root_canonical.as_path(), source_canonical.as_path()];
    if let Some(path) = attachment_dir.as_deref() {
        forbidden.push(path);
    }
    let cursor_dir = CursorDir::open_or_create(cursor_path, &forbidden)?;
    let _lock = cursor_dir.lock()?;
    if start {
        cursor_dir.assert_startable()?;
    }
    cursor_dir.cleanup_owned_files()?;

    let mode = if start { Mode::Start } else { Mode::Resume };
    let (cursor, started, resumed) = prepare_cursor(&cursor_dir, &manifest, &info, &store, start)?;
    report.started = started;
    report.resumed = resumed;
    report.cursor = Some(cursor.clone());
    report.persisted = Some(cursor.clone());
    Session::new(manifest, cursor_dir, store, info, report, mode, cursor).execute(limit, err)
}

fn prepare_cursor(
    cursor_dir: &CursorDir,
    manifest: &Manifest,
    info: &StoreInfo,
    store: &Store,
    start: bool,
) -> std::result::Result<(Cursor, bool, bool), Stop> {
    if start {
        cursor_dir.assert_startable()?;
        let mut fresh = fresh_cursor(manifest, info, store)?;
        cursor_dir.write(&mut fresh)?;
        return Ok((fresh, true, false));
    }
    let Some(loaded) = cursor_dir.load()? else {
        return Err(Stop::new(
            "missing_cursor",
            "no durable cursor in CURSOR_DIR; pass --start to begin",
        ));
    };
    validate_cursor(&loaded, manifest, info, store)?;
    Ok((loaded, false, true))
}

fn fresh_cursor(
    manifest: &Manifest,
    info: &StoreInfo,
    store: &Store,
) -> std::result::Result<Cursor, Stop> {
    let (last_request_id, last_receipt_digest) = match last_receipt_at(store, info, info.head)? {
        Some((request_id, digest)) => (Some(request_id), Some(digest)),
        None => (None, None),
    };
    Ok(Cursor {
        schema: cursor::SCHEMA.to_string(),
        manifest_sha256: manifest.raw_sha256.clone(),
        manifest_bytes: manifest.raw_bytes,
        namespace: manifest.namespace.clone(),
        store_id: info.store_id.to_string(),
        chunk_count: manifest.chunks.len() as u64,
        chunk_index: 0,
        byte_offset: 0,
        physical_line: 0,
        ack_head: info.head,
        ack_events: info.events,
        last_request_id,
        last_receipt_digest,
        state_checksum: String::new(),
        status: if manifest.chunks.is_empty() {
            "done".to_string()
        } else {
            "in_progress".to_string()
        },
    })
}

pub(crate) fn store_error(error: Error) -> Stop {
    let class = match &error {
        Error::OutcomeUnknown(_) => "outcome_unknown",
        Error::NeedsRecovery => "needs_recovery",
        Error::Corrupt(_) => "corrupt",
        Error::Storage(_) => "storage",
        Error::FullRepairRequired => "full_repair_required",
        Error::Io(_) => "io",
        Error::Invalid(_) => "invalid",
        Error::Limit(_) => "limit",
        Error::Unsupported(_) => "unsupported",
        Error::RequestConflict => "request_conflict",
    };
    Stop::new(class, error.to_string())
}
