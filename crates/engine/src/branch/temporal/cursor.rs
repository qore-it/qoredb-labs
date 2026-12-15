use super::{BranchCut, RangeQuery, RangeSelector};
use crate::{Error, Result, frame, types::validate_id};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write;

/// The last *examined* row can be filtered out of the response.
#[derive(Debug, Serialize, Deserialize)]
pub(super) enum Position {
    Key(String),
    Recorded(String, u64),
    Event(String, i64, u64),
}

impl Position {
    pub fn key(&self) -> &str {
        match self {
            Self::Key(k) | Self::Recorded(k, _) | Self::Event(k, ..) => k,
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(2 * bytes.len());
    for b in bytes {
        write!(text, "{b:02x}").expect("writing to String");
    }
    text
}

pub(super) fn encode(cut: &BranchCut, q: &RangeQuery, position: &Position) -> Result<String> {
    let mut hash = Sha256::new();
    hash.update(b"qoredb/range/v1\0");
    hash.update(frame::canonical(&(
        cut,
        q.selector.label(),
        q.kind(),
        &q.start,
        &q.end,
        &q.prefix,
        &q.contains,
        position,
    ))?);
    Ok(format!(
        "r1.{}.{}.{}",
        cut.sequence,
        hex(&frame::canonical(position)?),
        hex(&hash.finalize())
    ))
}

const INVALID: &str = "invalid range cursor";

fn parse(token: &str) -> Result<(u64, Position)> {
    let invalid = || Error::Invalid(INVALID);
    if token.len() > 4096 {
        return Err(invalid());
    }
    let mut parts = token.split('.');
    if parts.next() != Some("r1") {
        return Err(invalid());
    }
    let seq = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(invalid)?;
    let pos = parts.next().ok_or_else(invalid)?;
    let digest = parts.next().ok_or_else(invalid)?;
    if parts.next().is_some()
        || digest.len() != 64
        || !pos.len().is_multiple_of(2)
        || !pos
            .bytes()
            .chain(digest.bytes())
            .all(|b| b.is_ascii_hexdigit())
    {
        return Err(invalid());
    }
    let raw = (0..pos.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&pos[i..i + 2], 16).map_err(|_| invalid()))
        .collect::<Result<Vec<_>>>()?;
    let position: Position = serde_json::from_slice(&raw).map_err(|_| invalid())?;
    validate_id(position.key())?;
    Ok((seq, position))
}

/// Extract the recorded pin. `query_range` verifies the full binding.
pub fn range_cursor_sequence(token: &str) -> Result<u64> {
    parse(token).map(|(seq, _)| seq)
}

pub(super) fn resume(token: &str, cut: &BranchCut, q: &RangeQuery) -> Result<Position> {
    let (seq, pos) = parse(token)?;
    let valid = match (&pos, q.selector) {
        (_, RangeSelector::One(crate::Selector::Exact(_))) => false,
        (Position::Key(_), _) => true,
        (Position::Recorded(_, n), RangeSelector::All) => (1..=seq).contains(n),
        (Position::Recorded(_, n), RangeSelector::RecordedChanges { start, end }) => {
            *n <= seq && (start..end).contains(n)
        }
        (Position::Event(_, t, n), RangeSelector::EventChanges { start, end }) => {
            (1..=seq).contains(n) && (start..end).contains(t)
        }
        _ => false,
    };
    if !valid || seq != cut.sequence || !q.includes(pos.key()) || encode(cut, q, &pos)? != token {
        return Err(Error::Invalid("cursor does not match this range or cut"));
    }
    Ok(pos)
}
