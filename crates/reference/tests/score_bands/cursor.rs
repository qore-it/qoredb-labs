use qoredb::{Cut, SearchScore, SearchSelector, VersionId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

use super::format::{Policy, Refusal, Result};

#[derive(Clone, Debug)]
pub struct Mark {
    pub entity: String,
    pub id: VersionId,
    pub score: SearchScore,
}

#[derive(Serialize, Deserialize)]
struct Body {
    cut: Cut,
    terms: Vec<String>,
    selector: SearchSelector,
    policy: Policy,
    entity: String,
    transaction: u64,
    ordinal: u16,
    numerator: u64,
    denominator: u64,
}

fn body(
    cut: Cut,
    terms: &[String],
    selector: SearchSelector,
    policy: &Policy,
    mark: &Mark,
) -> Body {
    Body {
        cut,
        terms: terms.to_vec(),
        selector,
        policy: policy.clone(),
        entity: mark.entity.clone(),
        transaction: mark.id.transaction,
        ordinal: mark.id.ordinal,
        numerator: mark.score.numerator,
        denominator: mark.score.denominator,
    }
}

fn digest(body: &Body) -> Result<String> {
    let bytes = serde_json::to_vec(body).map_err(|_| Refusal::InvalidCursor)?;
    let mut hasher = Sha256::new();
    hasher.update(b"qoredb/score-bands/after/v1\0");
    hasher.update(&bytes);
    let mut out = String::new();
    for byte in hasher.finalize() {
        write!(out, "{byte:02x}").expect("writing to String cannot fail");
    }
    Ok(out)
}

fn hex_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for byte in text.as_bytes() {
        write!(out, "{byte:02x}").expect("writing to String cannot fail");
    }
    out
}

fn hex_decode(text: &str) -> Option<String> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let (chunks, _) = text.as_bytes().as_chunks::<2>();
    for pair in chunks {
        let hi = (pair[0] as char).to_digit(16)?;
        let lo = (pair[1] as char).to_digit(16)?;
        out.push((hi * 16 + lo) as u8);
    }
    String::from_utf8(out).ok()
}

pub fn token(
    cut: Cut,
    terms: &[String],
    selector: SearchSelector,
    policy: &Policy,
    mark: &Mark,
) -> Result<String> {
    let body = body(cut, terms, selector, policy, mark);
    let digest = digest(&body)?;
    Ok(format!(
        "b1.{}.{}.{}.{}.{}.{}.{}",
        cut.sequence,
        mark.id.transaction,
        mark.id.ordinal,
        mark.score.numerator,
        mark.score.denominator,
        hex_encode(&mark.entity),
        digest
    ))
}

pub fn parse(
    value: &str,
    cut: Cut,
    terms: &[String],
    selector: SearchSelector,
    policy: &Policy,
) -> Result<Mark> {
    if value.len() > 4096 {
        return Err(Refusal::InvalidCursor);
    }
    let mut parts = value.split('.');
    if parts.next() != Some("b1") {
        return Err(Refusal::InvalidCursor);
    }
    let sequence: u64 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or(Refusal::InvalidCursor)?;
    let transaction: u64 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or(Refusal::InvalidCursor)?;
    let ordinal: u16 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or(Refusal::InvalidCursor)?;
    let numerator: u64 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or(Refusal::InvalidCursor)?;
    let denominator: u64 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or(Refusal::InvalidCursor)?;
    let entity_hex = parts.next().ok_or(Refusal::InvalidCursor)?;
    let digest_part = parts.next().ok_or(Refusal::InvalidCursor)?;
    if parts.next().is_some()
        || digest_part.len() != 64
        || !digest_part.bytes().all(|b| b.is_ascii_hexdigit())
        || sequence != cut.sequence
        || transaction == 0
        || transaction > sequence
        || numerator == 0
        || denominator == 0
    {
        return Err(Refusal::InvalidCursor);
    }
    let entity = hex_decode(entity_hex).ok_or(Refusal::InvalidCursor)?;
    let mark = Mark {
        entity,
        id: VersionId {
            transaction,
            ordinal,
        },
        score: SearchScore {
            numerator,
            denominator,
        },
    };
    let expected = token(cut, terms, selector, policy, &mark)?;
    if expected != *value {
        return Err(Refusal::InvalidCursor);
    }
    Ok(mark)
}
