//! Read-only structural preflight for a caller-named normalized NDJSON source.
//!
//! This never opens a store and never writes to the source. It reuses the
//! ingest line reader and strict parser, classifies candidate records, and
//! streams a SHA-256 over every raw byte consumed, including blank, malformed
//! and oversized frames. It reports structural evidence only; duplicate IDs,
//! existing store state, entity history, retention and multi-PB capacity are not
//! validated.

mod report;
mod stream;

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::time::Instant;

use rustix::fs::{self as linux_fs, Mode, OFlags};

use super::parse::parse_request;
use super::{BoundedLine, DEFAULT_MAX_LINE_BYTES, MAX_LINE_BYTES, read_bounded};
use crate::args::Args;
use crate::output;
use crate::{Failure, Result};
use report::Report;
use stream::{SourceIdentity, bounded_reader};

pub fn run(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["max-bytes", "max-line-bytes", "request-id-prefix"])?;
    args.reject_extra_positionals(1)?;
    let input = args.arg(0, "INPUT")?;
    if input == "-" {
        return Err(Failure::usage(
            "source-check needs a named regular file; stdin has no held identity",
        ));
    }
    let max_bytes = args
        .optional_u64("max-bytes")?
        .ok_or_else(|| Failure::usage("source-check requires --max-bytes N"))?;
    if max_bytes == 0 {
        return Err(Failure::usage("--max-bytes must be at least 1"));
    }
    let max_line = args
        .optional_usize("max-line-bytes")?
        .unwrap_or(DEFAULT_MAX_LINE_BYTES);
    if max_line == 0 || max_line > MAX_LINE_BYTES {
        return Err(Failure::usage(format!(
            "--max-line-bytes must be 1..={MAX_LINE_BYTES}"
        )));
    }
    let prefix = super::request_id_arg(args)?;

    let started = Instant::now();
    let mut report = Report::new(input, max_bytes, max_line);
    let outcome = scan(&mut report, prefix.as_deref());
    report.elapsed = started.elapsed();
    let verdict = report.verdict();
    output::emit(out, &report.json())?;
    match outcome {
        Err(message) => Err(Failure::new(message)),
        Ok(()) if verdict == "shape_valid" => Ok(()),
        Ok(()) => Err(Failure::new(format!(
            "source shape is invalid: {} invalid record(s) in {} record(s)",
            report.counters.invalid_records, report.counters.records
        ))),
    }
}

fn scan(report: &mut Report, prefix: Option<&str>) -> std::result::Result<(), String> {
    let path = Path::new(report.input);
    let initial = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) => {
            return Err(report.refuse("unreadable_source", format!("cannot stat source: {error}")));
        }
    };
    if initial.file_type().is_symlink() {
        return Err(report.refuse(
            "symlink_source",
            "source is a symbolic link; pass the real regular file".to_string(),
        ));
    }
    if !initial.is_file() {
        return Err(report.refuse(
            "not_regular_file",
            "source is not a regular file".to_string(),
        ));
    }
    report.source_bytes = Some(initial.len());
    if initial.len() > report.max_bytes {
        return Err(report.refuse(
            "cap_exceeded",
            format!(
                "source length {} exceeds --max-bytes {}; refuse before reading",
                initial.len(),
                report.max_bytes
            ),
        ));
    }
    let initial_identity = SourceIdentity::of(&initial);

    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let file = match linux_fs::open(path, flags, Mode::empty()) {
        Ok(fd) => File::from(fd),
        Err(error) => {
            return Err(report.refuse("unreadable_source", format!("cannot open source: {error}")));
        }
    };
    let opened = match file.metadata() {
        Ok(metadata) => metadata,
        Err(error) => {
            return Err(report.refuse(
                "unreadable_source",
                format!("cannot read source metadata: {error}"),
            ));
        }
    };
    if !opened.is_file() {
        return Err(report.refuse(
            "not_regular_file",
            "opened source is not a regular file".to_string(),
        ));
    }
    let opened_identity = SourceIdentity::of(&opened);
    if opened_identity != initial_identity {
        return Err(report.refuse(
            "source_replaced",
            "source identity changed between naming and opening".to_string(),
        ));
    }

    let mut reader = bounded_reader(&file, opened.len());
    let mut buffer = Vec::with_capacity(64 * 1024);
    let mut line_number = 0u64;
    let mut reached_eof = false;
    let mut read_error: Option<String> = None;

    loop {
        match read_bounded(
            &mut reader,
            &mut buffer,
            report.max_line,
            &mut report.input_bytes,
        ) {
            Ok(BoundedLine::Eof) => {
                reached_eof = true;
                break;
            }
            Ok(BoundedLine::TooLong) => {
                line_number += 1;
                report.counters.lines += 1;
                report.counters.records += 1;
                report.counters.oversized_lines += 1;
                report.counters.invalid_records += 1;
                report.push_error(
                    line_number,
                    "oversized_line",
                    format!("line exceeds --max-line-bytes ({})", report.max_line),
                );
            }
            Ok(BoundedLine::Line) => {
                line_number += 1;
                report.counters.lines += 1;
                if buffer.starts_with(&[0xEF, 0xBB, 0xBF]) {
                    buffer.drain(..3);
                }
                if buffer.iter().all(|byte| byte.is_ascii_whitespace()) {
                    report.counters.blank_lines += 1;
                    continue;
                }
                report.counters.records += 1;
                match parse_request(&buffer, line_number, prefix) {
                    Ok((request, generated)) => {
                        if generated {
                            report.counters.generated_ids += 1;
                        } else {
                            report.counters.explicit_ids += 1;
                        }
                        match request.validate_shape() {
                            Ok(payload_bytes) => {
                                report.counters.valid_records += 1;
                                report.counters.candidate_payload_bytes = report
                                    .counters
                                    .candidate_payload_bytes
                                    .saturating_add(payload_bytes as u64);
                                report.counters.candidate_events = report
                                    .counters
                                    .candidate_events
                                    .saturating_add(request.mutations.len() as u64);
                            }
                            Err(error) => {
                                report.counters.shape_failures += 1;
                                report.counters.invalid_records += 1;
                                report.push_error(line_number, "invalid_shape", error.to_string());
                            }
                        }
                    }
                    Err(error) => {
                        report.counters.parse_failures += 1;
                        report.counters.invalid_records += 1;
                        report.push_error(line_number, error.class, error.message);
                    }
                }
            }
            Err(error) => {
                read_error = Some(error.to_string());
                break;
            }
        }
    }

    let handle_metadata = file.metadata();
    let digest = reader.digest_hex();
    let path_metadata = fs::symlink_metadata(path);
    report.sha256 = Some(digest);
    let path_after = path_metadata
        .as_ref()
        .ok()
        .map(|metadata| (metadata.is_file(), SourceIdentity::of(metadata)));
    let handle_after = handle_metadata.as_ref().ok().map(SourceIdentity::of);
    let (stable, changed) =
        held_source_stability(initial_identity, opened_identity, path_after, handle_after);
    report.stable = stable;
    report.changed = changed;
    report.input_complete = reached_eof && stable && report.input_bytes == opened.len();

    if let Some(error) = read_error {
        return Err(report.refuse("read_error", format!("read failed: {error}")));
    }
    if path_after.is_some_and(|(_, identity)| identity.length > report.max_bytes)
        || handle_after.is_some_and(|identity| identity.length > report.max_bytes)
    {
        return Err(report.refuse(
            "cap_exceeded",
            format!(
                "source grew past --max-bytes {} while being read",
                report.max_bytes
            ),
        ));
    }
    if !report.stable {
        return Err(report.refuse(
            "source_changed",
            format!(
                "source changed while held ({}); use a pinned copy",
                report.changed.join(", ")
            ),
        ));
    }
    Ok(())
}

fn held_source_stability(
    initial: SourceIdentity,
    opened: SourceIdentity,
    path_after: Option<(bool, SourceIdentity)>,
    handle_after: Option<SourceIdentity>,
) -> (bool, Vec<&'static str>) {
    let mut changed = Vec::new();
    match path_after {
        Some((true, identity)) => changed.extend(SourceIdentity::changed(initial, identity)),
        Some((false, _)) => changed.push("replaced_at_path"),
        None => changed.push("metadata unavailable"),
    }
    match handle_after {
        Some(identity) => changed.extend(SourceIdentity::changed(opened, identity)),
        None => changed.push("metadata unavailable"),
    }
    changed.sort_unstable();
    changed.dedup();
    let stable = changed.is_empty();
    (stable, changed)
}

#[cfg(test)]
mod tests;
