//! Unit tests for source-check's streamed digest and held-source identity.

use std::io::{BufReader, Cursor};

use sha2::{Digest, Sha256};

use super::report::Report;
use super::stream::{HashingReader, SourceIdentity, encode_hex};
use super::*;

#[test]
fn digest_covers_oversized_and_final_bytes_exactly() {
    let mut payload = vec![b'x'; 300];
    payload.push(b'\n');
    payload.extend_from_slice(b"{\"request_id\":\"ok\"}");
    let expected = encode_hex(&Sha256::digest(&payload));

    let mut reader = HashingReader::new(BufReader::with_capacity(7, Cursor::new(payload.clone())));
    let mut buffer = Vec::new();
    let mut bytes = 0u64;
    assert!(matches!(
        read_bounded(&mut reader, &mut buffer, 100, &mut bytes).unwrap(),
        BoundedLine::TooLong
    ));
    assert!(matches!(
        read_bounded(&mut reader, &mut buffer, 100, &mut bytes).unwrap(),
        BoundedLine::Line
    ));
    assert_eq!(&buffer, b"{\"request_id\":\"ok\"}");
    assert!(matches!(
        read_bounded(&mut reader, &mut buffer, 100, &mut bytes).unwrap(),
        BoundedLine::Eof
    ));
    assert_eq!(bytes, payload.len() as u64);
    assert_eq!(reader.digest_hex(), expected);
}

#[test]
fn identity_changes_are_reported_per_field() {
    let base = SourceIdentity {
        device: 1,
        inode: 2,
        length: 3,
        mtime_seconds: 4,
        mtime_nanos: 5,
        ctime_seconds: 7,
        ctime_nanos: 8,
    };
    assert!(SourceIdentity::changed(base, base).is_empty());

    let changed = SourceIdentity {
        device: 9,
        inode: 8,
        length: 7,
        mtime_seconds: 6,
        mtime_nanos: 5,
        ..base
    };
    assert_eq!(
        SourceIdentity::changed(base, changed),
        vec!["device", "inode", "length", "mtime"]
    );

    let only_time = SourceIdentity {
        mtime_nanos: 6,
        ..base
    };
    assert_eq!(SourceIdentity::changed(base, only_time), vec!["mtime"]);
    let metadata_change = SourceIdentity {
        ctime_nanos: 9,
        ..base
    };
    assert_eq!(
        SourceIdentity::changed(base, metadata_change),
        vec!["ctime"]
    );
}

#[test]
fn refused_report_keeps_zero_read_bytes_and_no_digest() {
    let mut report = Report::new("input.ndjson", 10, 1024);
    let message = report.refuse("cap_exceeded", "too large".to_string());
    assert_eq!(message, "too large");
    let json = report.json();
    assert_eq!(json["verdict"], "refused");
    assert_eq!(json["bytes"]["read"], 0);
    assert!(json["sha256"].is_null());
    assert_eq!(json["sha256_complete"], false);
    assert_eq!(json["refusal"]["class"], "cap_exceeded");
}

fn cli(args: &[&str]) -> (i32, String, String) {
    let argv = args.iter().map(std::ffi::OsString::from);
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = crate::run(argv, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).expect("utf-8 stdout"),
        String::from_utf8(err).expect("utf-8 stderr"),
    )
}

fn write_temp(dir: &std::path::Path, name: &str, body: &[u8]) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, body).expect("write fixture");
    path
}

#[test]
fn held_source_stability_detects_replacement_and_growth() {
    let base = SourceIdentity {
        device: 1,
        inode: 2,
        length: 3,
        mtime_seconds: 4,
        mtime_nanos: 5,
        ctime_seconds: 7,
        ctime_nanos: 8,
    };
    let (stable, changed) = held_source_stability(base, base, Some((true, base)), Some(base));
    assert!(stable);
    assert!(changed.is_empty());

    let (stable, changed) = held_source_stability(base, base, Some((false, base)), Some(base));
    assert!(!stable);
    assert_eq!(changed, vec!["replaced_at_path"]);

    let grown = SourceIdentity { length: 9, ..base };
    let (stable, changed) = held_source_stability(base, base, Some((true, base)), Some(grown));
    assert!(!stable);
    assert_eq!(changed, vec!["length"]);

    let (stable, changed) = held_source_stability(base, base, None, None);
    assert!(!stable);
    assert_eq!(changed, vec!["metadata unavailable"]);
}

#[test]
fn cli_qualifies_a_valid_source_and_reports_candidate_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let body = b"{\"request_id\":\"a\",\"mutations\":[{\"entity\":\"e\",\"operation\":{\"kind\":\"put\",\"payload\":\"one\"}}]}\n";
    let path = write_temp(temp.path(), "valid.ndjson", body);
    let (code, out, _) = cli(&[
        "source-check",
        path.to_str().unwrap(),
        "--max-bytes",
        "1000",
    ]);
    assert_eq!(code, 0);
    let json: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(json["verdict"], "shape_valid");
    assert_eq!(json["bytes"]["candidate_logical_payload"], 3);
    assert_eq!(json["candidates"]["transactions"], 1);
    assert_eq!(
        json["sha256"].as_str(),
        Some(encode_hex(&Sha256::digest(body)).as_str())
    );
}

#[test]
fn cli_refuses_an_oversized_regular_file_before_reading() {
    let temp = tempfile::tempdir().unwrap();
    let body = b"{\"mutation\":[]}\n";
    let path = write_temp(temp.path(), "one.ndjson", body);
    let (code, out, err) = cli(&[
        "source-check",
        path.to_str().unwrap(),
        "--max-bytes",
        &(body.len() - 1).to_string(),
    ]);
    assert_eq!(code, 1);
    let json: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(json["verdict"], "refused");
    assert_eq!(json["refusal"]["class"], "cap_exceeded");
    assert_eq!(json["bytes"]["read"], 0);
    assert!(json["sha256"].is_null());
    assert!(err.contains("exceeds --max-bytes"));
}

#[test]
fn cli_counts_blank_oversized_and_bom_frames_and_hashes_every_byte() {
    let temp = tempfile::tempdir().unwrap();
    let mut body = Vec::new();
    body.extend_from_slice(b"\n   \n");
    body.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    body.extend_from_slice(b"{\"request_id\":\"a\",\"mutations\":[{\"entity\":\"e\",\"operation\":{\"kind\":\"put\",\"payload\":\"v\"}}]}\n");
    body.extend(std::iter::repeat_n(b'x', 300));
    body.push(b'\n');
    let path = write_temp(temp.path(), "mixed.ndjson", &body);
    let (code, out, _) = cli(&[
        "source-check",
        path.to_str().unwrap(),
        "--max-bytes",
        "10000",
        "--max-line-bytes",
        "100",
    ]);
    assert_eq!(code, 1);
    let json: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(json["verdict"], "shape_invalid");
    assert_eq!(json["frames"]["lines"], 4);
    assert_eq!(json["frames"]["blank"], 2);
    assert_eq!(json["frames"]["records"], 2);
    assert_eq!(json["frames"]["valid"], 1);
    assert_eq!(json["frames"]["oversized"], 1);
    assert_eq!(json["frames"]["invalid"], 1);
    assert_eq!(json["bytes"]["read"], body.len());
    assert_eq!(json["sha256_complete"], true);
    assert_eq!(
        json["sha256"].as_str(),
        Some(encode_hex(&Sha256::digest(&body)).as_str())
    );
}

#[test]
fn cli_strict_inputs_never_echo_values_or_ids() {
    let temp = tempfile::tempdir().unwrap();
    let body = concat!(
        "{\"request_id\":\"dup-a\",\"request_id\":\"dup-b\",\"mutations\":[{\"entity\":\"e\",\"operation\":{\"kind\":\"put\",\"payload\":\"p\"}}]}\n",
        "{\"request_id\":null,\"mutations\":[{\"entity\":\"e\",\"operation\":{\"kind\":\"put\",\"payload\":\"p\"}}]}\n",
        "{\"request_id\":\"empty\",\"mutations\":[]}\n",
        "{\"request_id\":\"SECRET-ID\",\"mutations\":\"SECRET-PAYLOAD\"}\n",
        "{\"request_id\":\"good\",\"mutations\":[{\"entity\":\"e\",\"operation\":{\"kind\":\"put\",\"payload\":\"PRIVATE-PAYLOAD\"}}]}\n",
    );
    let path = write_temp(temp.path(), "strict.ndjson", body.as_bytes());
    let (code, out, err) = cli(&[
        "source-check",
        path.to_str().unwrap(),
        "--max-bytes",
        "10000",
    ]);
    assert_eq!(code, 1);
    let json: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(json["frames"]["valid"], 1);
    assert_eq!(json["frames"]["invalid"], 4);
    assert_eq!(json["frames"]["parse_failures"], 3);
    assert_eq!(json["frames"]["shape_failures"], 1);
    for private in ["SECRET-PAYLOAD", "SECRET-ID", "PRIVATE-PAYLOAD"] {
        assert!(!out.contains(private), "leaked {private}");
        assert!(!err.contains(private), "leaked {private}");
    }
}

#[test]
fn cli_counts_invalid_utf8_and_hashes_every_byte() {
    let temp = tempfile::tempdir().unwrap();
    let mut body = b"{\"request_id\":\"a\",\"mutations\":[{\"entity\":\"e\",\"operation\":{\"kind\":\"put\",\"payload\":\"v\"}}]}\n".to_vec();
    body.extend_from_slice(&[0xFF, 0xFE, b'\n']);
    let path = write_temp(temp.path(), "utf8.ndjson", &body);
    let (code, out, _) = cli(&[
        "source-check",
        path.to_str().unwrap(),
        "--max-bytes",
        "10000",
    ]);
    assert_eq!(code, 1);
    let json: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(json["frames"]["valid"], 1);
    assert_eq!(json["frames"]["parse_failures"], 1);
    assert_eq!(json["frames"]["invalid"], 1);
    assert_eq!(
        json["sha256"].as_str(),
        Some(encode_hex(&Sha256::digest(&body)).as_str())
    );
    assert_eq!(json["sha256_complete"], true);
}

#[test]
fn appended_bytes_cannot_extend_the_admitted_reader_even_without_a_newline() {
    let tmp = tempfile::tempdir().unwrap();
    let path = write_temp(tmp.path(), "grow", b"old record");
    let file = File::open(&path).unwrap();
    let admitted = file.metadata().unwrap().len();
    let mut reader = bounded_reader(&file, admitted);
    let mut grow = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    grow.write_all(&vec![b'x'; 128 * 1024]).unwrap();
    let mut data = Vec::new();
    std::io::Read::read_to_end(&mut reader, &mut data).unwrap();
    assert_eq!(data, b"old record");
    assert_eq!(reader.digest_hex(), encode_hex(&Sha256::digest(&data)));
    assert!(file.metadata().unwrap().len() > admitted);
}

#[test]
fn cli_hashes_and_parses_a_final_line_without_newline() {
    let temp = tempfile::tempdir().unwrap();
    let body = b"{\"request_id\":\"a\",\"mutations\":[{\"entity\":\"e\",\"operation\":{\"kind\":\"put\",\"payload\":\"v\"}}]}";
    let path = write_temp(temp.path(), "tail.ndjson", body);
    let (code, out, _) = cli(&[
        "source-check",
        path.to_str().unwrap(),
        "--max-bytes",
        "10000",
    ]);
    assert_eq!(code, 0);
    let json: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(json["frames"]["lines"], 1);
    assert_eq!(json["frames"]["valid"], 1);
    assert_eq!(json["bytes"]["read"], body.len());
    assert_eq!(
        json["sha256"].as_str(),
        Some(encode_hex(&Sha256::digest(body)).as_str())
    );
    assert_eq!(json["sha256_complete"], true);
}

#[test]
fn cli_counts_an_oversized_line_at_eof() {
    let temp = tempfile::tempdir().unwrap();
    let body = vec![b'x'; 300];
    let path = write_temp(temp.path(), "long-eof.ndjson", &body);
    let (code, out, _) = cli(&[
        "source-check",
        path.to_str().unwrap(),
        "--max-bytes",
        "10000",
        "--max-line-bytes",
        "100",
    ]);
    assert_eq!(code, 1);
    let json: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(json["frames"]["lines"], 1);
    assert_eq!(json["frames"]["oversized"], 1);
    assert_eq!(json["frames"]["records"], 1);
    assert_eq!(
        json["sha256"].as_str(),
        Some(encode_hex(&Sha256::digest(&body)).as_str())
    );
    assert_eq!(json["sha256_complete"], true);
}

#[test]
fn cli_usage_errors_do_not_print_a_summary() {
    let temp = tempfile::tempdir().unwrap();
    let path = write_temp(temp.path(), "one.ndjson", b"{}\n");
    let (code, out, _) = cli(&["source-check", path.to_str().unwrap()]);
    assert_eq!(code, 2);
    assert!(out.is_empty());
    let (code, out, _) = cli(&["source-check", "-", "--max-bytes", "10"]);
    assert_eq!(code, 2);
    assert!(out.is_empty());
}
