//! Bounded JSONL fixture loading for calibration and evaluation.
//!
//! Fixture files are explicitly synthetic in this crate. The loader enforces
//! file, frame-count, frame-size and hex bounds so calibration cannot be driven
//! by unbounded input.

use std::io::Read;
use std::path::Path;

use serde::Deserialize;

use crate::error::FixtureError;
use crate::label::{MAX_LABEL_FRAME_BYTES, MIN_LABEL_FRAME_BYTES};

/// Largest fixture file accepted.
pub const MAX_FIXTURE_BYTES: u64 = 32 * 1024 * 1024;
/// Largest number of frames accepted from one fixture file.
pub const MAX_FIXTURE_FRAMES: usize = 100_000;

#[derive(Debug, Clone)]
pub struct FixtureSet {
    pub name: String,
    pub frames: Vec<Vec<u8>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureLine {
    id: String,
    frame_hex: String,
}

/// Load a bounded JSONL fixture with `{"id":"...","frame_hex":"..."}` records.
pub fn load_jsonl_frames(path: impl AsRef<Path>) -> Result<FixtureSet, FixtureError> {
    let path = path.as_ref();
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_FIXTURE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FIXTURE_BYTES {
        return Err(FixtureError::FileTooLarge {
            len: bytes.len() as u64,
            max: MAX_FIXTURE_BYTES,
        });
    }
    let text = String::from_utf8(bytes).map_err(|error| FixtureError::InvalidUtf8 {
        detail: error.to_string(),
    })?;

    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "fixture".into());
    let mut frames = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line_number = index + 1;
        if line.trim().is_empty() {
            continue;
        }
        let record: FixtureLine = serde_json::from_str(line)?;
        if record.id.trim().is_empty() {
            return Err(FixtureError::MissingId { line: line_number });
        }
        let frame = decode_hex(&record.frame_hex).map_err(|detail| FixtureError::InvalidHex {
            line: line_number,
            detail,
        })?;
        if frame.is_empty() {
            return Err(FixtureError::EmptyFrame { line: line_number });
        }
        if frame.len() < MIN_LABEL_FRAME_BYTES {
            return Err(FixtureError::FrameTooSmall {
                line: line_number,
                len: frame.len(),
                min: MIN_LABEL_FRAME_BYTES,
            });
        }
        if frame.len() > MAX_LABEL_FRAME_BYTES {
            return Err(FixtureError::FrameTooLarge {
                line: line_number,
                len: frame.len(),
                max: MAX_LABEL_FRAME_BYTES,
            });
        }
        frames.push(frame);
        if frames.len() > MAX_FIXTURE_FRAMES {
            return Err(FixtureError::TooManyFrames {
                count: frames.len(),
                max: MAX_FIXTURE_FRAMES,
            });
        }
    }
    Ok(FixtureSet { name, frames })
}

fn decode_hex(text: &str) -> Result<Vec<u8>, String> {
    if !text.len().is_multiple_of(2) {
        return Err("hex length must be even".into());
    }
    let expected = text.len() / 2;
    if expected > MAX_LABEL_FRAME_BYTES {
        return Err(format!(
            "decoded frame would exceed {MAX_LABEL_FRAME_BYTES} bytes"
        ));
    }
    let mut output = Vec::with_capacity(expected);
    let bytes = text.as_bytes();
    let (pairs, _) = bytes.as_chunks::<2>();
    for pair in pairs {
        let high = hex_value(pair[0])?;
        let low = hex_value(pair[1])?;
        output.push((high << 4) | low);
    }
    Ok(output)
}

fn hex_value(byte: u8) -> Result<u8, String> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(format!("invalid hex character {:?}", byte as char)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip() {
        let encoded = "68656c6c6f";
        assert_eq!(decode_hex(encoded).unwrap(), b"hello");
    }

    #[test]
    fn rejects_invalid_hex() {
        assert!(decode_hex("xyz").is_err());
        assert!(decode_hex("abc").is_err());
    }
}
