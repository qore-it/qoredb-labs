//! Streaming NDJSON ingest: one commit request per line, bounded per line, with
//! stable request IDs, replay detection and honest partial-progress reporting.

mod parse;
mod source_check;

pub(crate) use source_check::run as check_source;

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::time::Instant;

use qoredb::{CommitRequest, Error, Receipt, Store};
use serde_json::Value;

use crate::args::Args;
use crate::branch;
use crate::commands;
use crate::output;
use crate::{Failure, Result, fail};
pub(crate) use parse::parse_request;

/// Fixed portable maximum for one input line, including JSON overhead.
pub const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;
pub const DEFAULT_MAX_LINE_BYTES: usize = MAX_LINE_BYTES;
const MAX_REPORTED_ERRORS: usize = 12;

pub enum BoundedLine {
    Eof,
    Line,
    TooLong,
}

/// Read one line without holding more than `max` bytes of it. An oversized line
/// is drained to its newline so the next line still parses. `streamed` counts
/// every byte consumed from the reader, including newlines and discarded bytes.
pub fn read_bounded(
    reader: &mut dyn BufRead,
    buf: &mut Vec<u8>,
    max: usize,
    streamed: &mut u64,
) -> std::io::Result<BoundedLine> {
    buf.clear();
    let mut oversized = false;
    loop {
        let (newline, chunk_len) = {
            let available = reader.fill_buf()?;
            if available.is_empty() {
                return Ok(if buf.is_empty() && !oversized {
                    BoundedLine::Eof
                } else if oversized {
                    BoundedLine::TooLong
                } else {
                    BoundedLine::Line
                });
            }
            (
                available.iter().position(|&byte| byte == b'\n'),
                available.len(),
            )
        };
        match newline {
            Some(position) => {
                if !oversized {
                    if buf.len() + position > max {
                        reader.consume(position + 1);
                        *streamed += position as u64 + 1;
                        return Ok(BoundedLine::TooLong);
                    }
                    let available = reader.fill_buf()?;
                    buf.extend_from_slice(&available[..position]);
                }
                reader.consume(position + 1);
                *streamed += position as u64 + 1;
                return Ok(if oversized {
                    BoundedLine::TooLong
                } else {
                    BoundedLine::Line
                });
            }
            None => {
                if !oversized {
                    if buf.len() + chunk_len > max {
                        oversized = true;
                        buf.clear();
                    } else {
                        let available = reader.fill_buf()?;
                        buf.extend_from_slice(available);
                    }
                }
                reader.consume(chunk_len);
                *streamed += chunk_len as u64;
            }
        }
    }
}

/// Stop reading and require operator attention. These errors mean the store's
/// durable state or its trustworthiness is not known from this handle.
fn fatal_class(error: &Error) -> Option<&'static str> {
    match error {
        Error::OutcomeUnknown(_) => Some("outcome_unknown"),
        Error::NeedsRecovery => Some("needs_recovery"),
        Error::Corrupt(_) => Some("corrupt"),
        Error::Storage(_) => Some("storage"),
        Error::FullRepairRequired => Some("full_repair_required"),
        Error::Io(_) => Some("io"),
        Error::Invalid(_) | Error::Limit(_) | Error::Unsupported(_) | Error::RequestConflict => {
            None
        }
    }
}

struct Fatal {
    line: u64,
    request_id: Option<String>,
    class: &'static str,
    error: String,
}

#[cfg(feature = "learned-storage")]
fn commit_one(
    store: &mut Store,
    request: &CommitRequest,
    model: Option<&qoredb_storage_ml::Model>,
) -> std::result::Result<Receipt, Error> {
    match model {
        Some(model) => store.commit_with_policy(request, model),
        None => store.commit(request),
    }
}

#[cfg(not(feature = "learned-storage"))]
fn commit_one(
    store: &mut Store,
    request: &CommitRequest,
    _model: Option<&()>,
) -> std::result::Result<Receipt, Error> {
    store.commit(request)
}

fn request_id_arg(args: &Args) -> Result<Option<String>> {
    match args.value("request-id-prefix") {
        Some("") => Err(Failure::usage("--request-id-prefix must not be empty")),
        Some(prefix) => Ok(Some(prefix.to_string())),
        None => Ok(None),
    }
}

pub fn run(args: &Args, out: &mut dyn Write, err: &mut dyn Write) -> Result<()> {
    branch::reject_main_only(args, "ingest")?;
    args.reject_unknown(&[
        "cache-bytes",
        "request-id-prefix",
        "max-line-bytes",
        "limit",
        "continue-on-error",
        "progress-every",
        "storage-model",
        "tier-dir",
    ])?;
    args.reject_extra_positionals(2)?;
    let root = args.arg(0, "ROOT")?;
    let input = args.arg(1, "INPUT")?;
    let prefix = request_id_arg(args)?;
    let max_line = args
        .optional_usize("max-line-bytes")?
        .unwrap_or(DEFAULT_MAX_LINE_BYTES);
    if max_line == 0 || max_line > MAX_LINE_BYTES {
        return Err(Failure::usage(format!(
            "--max-line-bytes must be 1..={MAX_LINE_BYTES}"
        )));
    }
    let limit = match args.optional_u64("limit")? {
        Some(0) => return Err(Failure::usage("--limit must be at least 1")),
        limit => limit,
    };
    let continue_on_error = args.has("continue-on-error");
    let progress_every = args.optional_u64("progress-every")?.unwrap_or(0);
    let storage_model = args.value("storage-model").map(str::to_string);

    #[cfg(feature = "learned-storage")]
    let model = match storage_model.as_deref() {
        Some(path) => Some(
            qoredb_storage_ml::Model::load(std::path::Path::new(path)).map_err(|error| {
                Failure::new(format!("failed to load storage model {path}: {error}"))
            })?,
        ),
        None => None,
    };
    #[cfg(not(feature = "learned-storage"))]
    let model: Option<()> = {
        if let Some(path) = storage_model.as_deref() {
            return Err(Failure::usage(format!(
                "--storage-model {path} requires a build with --features learned-storage"
            )));
        }
        None
    };

    let reader: Box<dyn BufRead> = if input == "-" {
        Box::new(BufReader::with_capacity(64 * 1024, std::io::stdin()))
    } else {
        let file = File::open(input)
            .map_err(|error| Failure::new(format!("cannot open {input}: {error}")))?;
        Box::new(BufReader::with_capacity(64 * 1024, file))
    };
    let mut store = Store::open_without_full_repair_bound(
        root,
        commands::store_options(args)?,
        commands::tier_dir(args)?,
    )
    .map_err(fail)?;
    let initial = store.info().map_err(fail)?;
    let head_before = initial.head;
    let events_before = initial.events;
    let mut next_sequence = head_before
        .checked_add(1)
        .ok_or_else(|| Failure::new("store head is exhausted"))?;

    let started = Instant::now();
    let mut reader = reader;
    let mut buffer = Vec::with_capacity(64 * 1024);
    let mut line_number = 0u64;
    let mut lines = 0u64;
    let mut records = 0u64;
    let mut committed = 0u64;
    let mut failed = 0u64;
    let mut events_committed = 0u64;
    let mut streamed_bytes = 0u64;
    let mut explicit_ids = 0u64;
    let mut generated_ids = 0u64;
    let mut replayed = 0u64;
    let mut last_new_sequence = None;
    let mut reached_eof = false;
    let mut uncertain = false;
    let mut fatal: Option<Fatal> = None;
    let mut stream_error: Option<String> = None;
    let mut errors: Vec<Value> = Vec::new();

    loop {
        if limit.is_some_and(|limit| committed >= limit) {
            break;
        }
        let line = match read_bounded(reader.as_mut(), &mut buffer, max_line, &mut streamed_bytes) {
            Ok(line) => line,
            Err(error) => {
                stream_error = Some(error.to_string());
                break;
            }
        };
        match line {
            BoundedLine::Eof => {
                reached_eof = true;
                break;
            }
            BoundedLine::TooLong => {
                line_number += 1;
                lines += 1;
                records += 1;
                failed += 1;
                if errors.len() < MAX_REPORTED_ERRORS {
                    errors.push(serde_json::json!({
                        "line": line_number,
                        "error": format!("line exceeds --max-line-bytes ({max_line})"),
                    }));
                }
                if !continue_on_error {
                    break;
                }
            }
            BoundedLine::Line => {
                line_number += 1;
                lines += 1;
                if buffer.starts_with(&[0xEF, 0xBB, 0xBF]) {
                    buffer.drain(..3);
                }
                if buffer.iter().all(|byte| byte.is_ascii_whitespace()) {
                    continue;
                }
                records += 1;
                let request = match parse_request(&buffer, line_number, prefix.as_deref()) {
                    Ok((request, generated)) => {
                        if generated {
                            generated_ids += 1;
                        } else {
                            explicit_ids += 1;
                        }
                        request
                    }
                    Err(error) => {
                        failed += 1;
                        if errors.len() < MAX_REPORTED_ERRORS {
                            errors.push(serde_json::json!({
                                "line": line_number,
                                "error": error.to_string(),
                            }));
                        }
                        if !continue_on_error {
                            break;
                        }
                        continue;
                    }
                };
                match commit_one(&mut store, &request, model.as_ref()) {
                    Ok(receipt) => {
                        if receipt.sequence < next_sequence {
                            replayed += 1;
                            continue;
                        }
                        if receipt.sequence != next_sequence {
                            failed += 1;
                            fatal = Some(Fatal {
                                line: line_number,
                                request_id: Some(request.request_id.clone()),
                                class: "sequence_gap",
                                error: format!(
                                    "receipt sequence {} is not the expected contiguous {}",
                                    receipt.sequence, next_sequence
                                ),
                            });
                            break;
                        }
                        if usize::from(receipt.events) != request.mutations.len() {
                            failed += 1;
                            fatal = Some(Fatal {
                                line: line_number,
                                request_id: Some(request.request_id.clone()),
                                class: "receipt_mismatch",
                                error: format!(
                                    "receipt reports {} event(s) for {} mutation(s)",
                                    receipt.events,
                                    request.mutations.len()
                                ),
                            });
                            break;
                        }
                        committed += 1;
                        events_committed += u64::from(receipt.events);
                        last_new_sequence = Some(receipt.sequence);
                        next_sequence = next_sequence.saturating_add(1);
                        if progress_every > 0 && committed.is_multiple_of(progress_every) {
                            output::progress(
                                err,
                                &serde_json::json!({
                                    "progress": {
                                        "records": records,
                                        "committed": committed,
                                        "replayed": replayed,
                                        "failed": failed,
                                        "events": events_committed,
                                        "sequence": receipt.sequence,
                                    }
                                }),
                            );
                        }
                    }
                    Err(error) => {
                        failed += 1;
                        let error_text = error.to_string();
                        if errors.len() < MAX_REPORTED_ERRORS {
                            errors.push(serde_json::json!({
                                "line": line_number,
                                "request_id": request.request_id,
                                "error": error_text,
                            }));
                        }
                        if let Some(class) = fatal_class(&error) {
                            uncertain = class == "outcome_unknown";
                            fatal = Some(Fatal {
                                line: line_number,
                                request_id: Some(request.request_id),
                                class,
                                error: error_text,
                            });
                            break;
                        }
                        if !continue_on_error {
                            break;
                        }
                    }
                }
            }
        }
    }

    let elapsed = started.elapsed();
    let info = store.info();
    let (store_value, observed, store_error) = match &info {
        Ok(info) => (
            output::to_value(info)?,
            Some((info.head, info.events)),
            None,
        ),
        Err(error) => (Value::Null, None, Some(error.to_string())),
    };
    let expected_head = next_sequence.saturating_sub(1);
    let expected_events = events_before.saturating_add(events_committed);
    let consistent = observed == Some((expected_head, expected_events));
    let reported_errors = errors.len();
    let fatal_value = fatal.as_ref().map(|fatal| {
        serde_json::json!({
            "line": fatal.line,
            "request_id": fatal.request_id,
            "class": fatal.class,
            "error": fatal.error,
        })
    });
    let summary = serde_json::json!({
        "root": root,
        "input": input,
        "lines": lines,
        "records": records,
        "committed": committed,
        "replayed": replayed,
        "failed": failed,
        "events_committed": events_committed,
        "head_before": head_before,
        "head_after": observed.map(|(head, _)| head),
        "last_sequence": last_new_sequence,
        "streamed_bytes": streamed_bytes,
        "input_complete": reached_eof,
        "input_accounting": "streamed_bytes counts every byte read from INPUT, including newlines and drained oversized lines; it is not the file size when input_complete is false",
        "elapsed_ms": elapsed.as_millis() as u64,
        "commits_per_second": output::rate(committed, elapsed),
        "streamed_bytes_per_second": output::bytes_per_second(streamed_bytes, elapsed),
        "request_ids": {
            "explicit": explicit_ids,
            "generated": generated_ids,
            "generator": prefix.map(|prefix| format!("{prefix}/<physical line>")),
        },
        "errors": errors,
        "errors_reported": reported_errors,
        "errors_truncated": failed > reported_errors as u64,
        "fatal": fatal_value,
        "uncertain": uncertain,
        "stream_error": stream_error,
        "store_consistent": consistent,
        "verification": {
            "expected_head": expected_head,
            "expected_events": expected_events,
            "observed_head": observed.map(|(head, _)| head),
            "observed_events": observed.map(|(_, events)| events),
            "error": store_error,
        },
        "store": store_value,
    });
    output::emit(out, &summary)?;

    if failed > 0 || fatal.is_some() || stream_error.is_some() || !consistent {
        return Err(Failure::new(format!(
            "ingest incomplete: {committed} new commit(s), {replayed} replay(s), {failed} failure(s), store_consistent={consistent}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
