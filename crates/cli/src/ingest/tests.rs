//! Bounded-reader and error-classification tests for ingest.
use std::io::{BufReader, Cursor};

use super::*;

#[test]
fn bounded_reader_rejects_long_line_then_resyncs_and_counts_bytes() {
    let mut payload = vec![b'x'; 500];
    payload.push(b'\n');
    payload.extend_from_slice(b"{\"request_id\":\"ok\"}\n");
    let total = payload.len() as u64;
    let cursor = Cursor::new(payload);
    let mut reader = BufReader::with_capacity(7, cursor);
    let mut buffer = Vec::new();
    let mut streamed = 0u64;
    assert!(matches!(
        read_bounded(&mut reader, &mut buffer, 100, &mut streamed).unwrap(),
        BoundedLine::TooLong
    ));
    assert!(matches!(
        read_bounded(&mut reader, &mut buffer, 100, &mut streamed).unwrap(),
        BoundedLine::Line
    ));
    assert_eq!(&buffer, b"{\"request_id\":\"ok\"}");
    assert_eq!(streamed, total);
}

#[test]
fn bounded_reader_handles_no_trailing_newline_and_empty_lines() {
    let cursor = Cursor::new(b"\n\nlast".to_vec());
    let mut reader = BufReader::with_capacity(3, cursor);
    let mut buffer = Vec::new();
    let mut streamed = 0u64;
    assert!(matches!(
        read_bounded(&mut reader, &mut buffer, 32, &mut streamed).unwrap(),
        BoundedLine::Line
    ));
    assert!(buffer.is_empty());
    assert!(matches!(
        read_bounded(&mut reader, &mut buffer, 32, &mut streamed).unwrap(),
        BoundedLine::Line
    ));
    assert!(matches!(
        read_bounded(&mut reader, &mut buffer, 32, &mut streamed).unwrap(),
        BoundedLine::Line
    ));
    assert_eq!(&buffer, b"last");
    assert!(matches!(
        read_bounded(&mut reader, &mut buffer, 32, &mut streamed).unwrap(),
        BoundedLine::Eof
    ));
    assert_eq!(streamed, 6);
}

#[test]
fn classifies_store_uncertainty_separately_from_request_errors() {
    assert_eq!(
        fatal_class(&Error::OutcomeUnknown("ack lost".into())),
        Some("outcome_unknown")
    );
    assert_eq!(fatal_class(&Error::NeedsRecovery), Some("needs_recovery"));
    assert_eq!(fatal_class(&Error::Corrupt("bad")), Some("corrupt"));
    assert_eq!(fatal_class(&Error::Storage("bad".into())), Some("storage"));
    assert_eq!(fatal_class(&Error::RequestConflict), None);
    assert_eq!(fatal_class(&Error::Limit("big")), None);
}
