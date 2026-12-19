//! Bounded, strict intake parsing. Every string is untrusted data.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::GoalError;

pub(crate) const INTAKE_SCHEMA: &str = "qoredb-goals/research-intake/v1";
pub(crate) const TASK: &str = "qoredb.multi-pb";
pub(crate) const MAX_RAW_BYTES: usize = 512 * 1024;
pub(crate) const MAX_OUTPUT_BYTES: usize = 512 * 1024;
pub(crate) const MAX_SOURCES: usize = 32;
pub(crate) const MAX_ID: usize = 64;
pub(crate) const MAX_TITLE: usize = 160;
pub(crate) const MAX_URL: usize = 384;
pub(crate) const MAX_SECTION: usize = 128;
pub(crate) const MAX_FINDING: usize = 384;
pub(crate) const MAX_LIMIT: usize = 256;
pub(crate) const MAX_TEST: usize = 256;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Intake {
    pub schema: String,
    pub task: String,
    pub sources: Vec<Source>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Source {
    pub id: String,
    pub title: String,
    pub url: String,
    pub section: String,
    pub reviewed: String,
    pub finding: String,
    pub limit: String,
    pub test: String,
}

fn invalid(message: impl Into<String>) -> GoalError {
    GoalError::Invalid(message.into())
}

pub(crate) fn parse(raw: &[u8]) -> Result<Intake, GoalError> {
    if raw.len() > MAX_RAW_BYTES {
        return Err(invalid("research intake exceeds 512 KiB"));
    }
    let intake: Intake = serde_json::from_slice(raw)?;
    if intake.schema != INTAKE_SCHEMA {
        return Err(invalid(format!(
            "research intake schema must be {INTAKE_SCHEMA}"
        )));
    }
    if intake.task != TASK {
        return Err(invalid(format!("research intake task must be {TASK}")));
    }
    if intake.sources.len() > MAX_SOURCES {
        return Err(invalid("research intake has at most 32 sources"));
    }
    let mut ids = BTreeSet::new();
    let mut locations = BTreeSet::new();
    for source in &intake.sources {
        validate_source(source)?;
        if !ids.insert(source.id.as_str()) {
            return Err(invalid(format!("duplicate source id {}", source.id)));
        }
        if !locations.insert((source.url.as_str(), source.section.as_str())) {
            return Err(invalid(format!(
                "duplicate source url/section for {}",
                source.id
            )));
        }
    }
    Ok(intake)
}

fn validate_source(source: &Source) -> Result<(), GoalError> {
    validate_slug(&source.id)?;
    for (label, value, limit) in [
        ("title", &source.title, MAX_TITLE),
        ("section", &source.section, MAX_SECTION),
        ("finding", &source.finding, MAX_FINDING),
        ("limit", &source.limit, MAX_LIMIT),
        ("test", &source.test, MAX_TEST),
    ] {
        validate_text(label, value, limit)?;
    }
    validate_url(&source.url)?;
    validate_date(&source.reviewed)?;
    Ok(())
}

fn validate_text(label: &str, value: &str, limit: usize) -> Result<(), GoalError> {
    if value.trim().is_empty() {
        return Err(invalid(format!("source {label} must be non-blank")));
    }
    if value.chars().any(|c| c.is_control()) {
        return Err(invalid(format!(
            "source {label} contains control characters"
        )));
    }
    if value.len() > limit {
        return Err(invalid(format!("source {label} exceeds {limit} bytes")));
    }
    Ok(())
}

fn validate_slug(id: &str) -> Result<(), GoalError> {
    if id.is_empty() || id == "." || id == ".." || id.len() > MAX_ID {
        return Err(invalid("invalid source id"));
    }
    let mut bytes = id.bytes();
    let Some(first) = bytes.next() else {
        return Err(invalid("invalid source id"));
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return Err(invalid("source id must be a lowercase slug"));
    }
    if !bytes
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(invalid("source id must be a lowercase slug"));
    }
    Ok(())
}

fn validate_url(url: &str) -> Result<(), GoalError> {
    if url.trim().is_empty() {
        return Err(invalid("source url must be non-blank"));
    }
    if url.len() > MAX_URL {
        return Err(invalid("source url exceeds 384 bytes"));
    }
    if !url.is_ascii() {
        return Err(invalid("source url must be ASCII"));
    }
    if url.bytes().any(|b| {
        b.is_ascii_control() || matches!(b, b' ' | b'\\' | b'"' | b'\'' | b'<' | b'>' | b'`' | b'|')
    }) {
        return Err(invalid("source url contains unsafe characters"));
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return Err(invalid("source url must use https:// with a host"));
    };
    if rest.is_empty() {
        return Err(invalid("source url must use https:// with a host"));
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    if authority.is_empty()
        || authority.contains('@')
        || authority.starts_with('.')
        || authority.ends_with('.')
        || authority.contains("..")
    {
        return Err(invalid("source url has an untrusted authority"));
    }
    if tail
        .split(['/', '?', '#'])
        .any(|part| part == ".." || part == ".")
    {
        return Err(invalid("source url contains a path-like traversal"));
    }
    validate_authority(authority)
}

fn validate_authority(authority: &str) -> Result<(), GoalError> {
    if authority.starts_with('[') {
        let Some(close) = authority.find(']') else {
            return Err(invalid("source url has an invalid host"));
        };
        let inner = authority.get(1..close).unwrap_or("");
        if inner.is_empty()
            || !inner
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || matches!(b, b':' | b'.'))
        {
            return Err(invalid("source url has an invalid host"));
        }
        let remainder = authority.get(close + 1..).unwrap_or("");
        if !remainder.is_empty() {
            let Some(port) = remainder.strip_prefix(':') else {
                return Err(invalid("source url has an invalid host"));
            };
            validate_port(port)?;
        }
        return Ok(());
    }
    let host = match authority.split_once(':') {
        Some((host, port)) => {
            if port.contains(':') {
                return Err(invalid("source url has an invalid port"));
            }
            validate_port(port)?;
            host
        }
        None => authority,
    };
    if !host.contains('.') {
        return Err(invalid("source url host must be a domain or address"));
    }
    let labels: Vec<&str> = host.split('.').collect();
    for label in &labels {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(invalid("source url has an invalid host"));
        }
    }
    let last = labels.last().copied().unwrap_or("");
    if last.len() < 2 || !last.bytes().any(|b| b.is_ascii_alphabetic()) {
        return Err(invalid("source url has an invalid host"));
    }
    Ok(())
}

fn validate_port(port: &str) -> Result<(), GoalError> {
    if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid("source url has an invalid port"));
    }
    match port.parse::<u16>() {
        Ok(0) | Err(_) => Err(invalid("source url has an invalid port")),
        Ok(_) => Ok(()),
    }
}

fn validate_date(value: &str) -> Result<(), GoalError> {
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || bytes.get(4) != Some(&b'-')
        || bytes.get(7) != Some(&b'-')
        || !bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
    {
        return Err(invalid("source reviewed must be YYYY-MM-DD"));
    }
    let year = parse_digits(bytes.get(0..4).unwrap_or(&[]));
    let month = parse_digits(bytes.get(5..7).unwrap_or(&[]));
    let day = parse_digits(bytes.get(8..10).unwrap_or(&[]));
    let (Some(year), Some(month), Some(day)) = (year, month, day) else {
        return Err(invalid("source reviewed must be YYYY-MM-DD"));
    };
    if year == 0 || !(1..=12).contains(&month) {
        return Err(invalid("source reviewed is not a valid date"));
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if day == 0 || day > days {
        return Err(invalid("source reviewed is not a valid date"));
    }
    Ok(())
}

fn parse_digits(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() {
        return None;
    }
    let mut value = 0u32;
    for &b in bytes {
        if !b.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add(u32::from(b - b'0'))?;
    }
    Some(value)
}
