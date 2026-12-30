//! Immutable fixed-run pack records in two canonical encodings.

use super::codec::{CodecError, Ordinal, get_str, get_varint, put_str, put_varint, sha256};
use std::collections::BTreeSet;

const MAGIC: &[u8; 4] = b"RLCK";
const ENV_VERSION: u8 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub key: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub seq: Ordinal,
    pub request: String,
    pub intent: String,
    pub members: Vec<Member>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    V1 = 1,
    V2 = 2,
}

impl Format {
    pub fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            1 => Some(Self::V1),
            2 => Some(Self::V2),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::V1 => "v1-text",
            Self::V2 => "v2-binary",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unit {
    pub domain: String,
    pub segment: Ordinal,
    pub format: Format,
    pub records: Vec<Record>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatError {
    Codec(CodecError),
    BadMagic,
    BadVersion,
    BadFormat,
    BadDomain,
    BadCount,
    BadDigest,
    BadText,
    Truncated,
    Trailing,
    BadSeq,
    EmptyMembers,
    DuplicateKey,
    DuplicateRequest,
    BadRequest,
    BadIntent,
    BadField,
}

impl From<CodecError> for FormatError {
    fn from(error: CodecError) -> Self {
        Self::Codec(error)
    }
}

fn safe_v1(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b':' | b'.'))
}

fn validate_record(record: &Record) -> Result<(), FormatError> {
    if record.request.is_empty() {
        return Err(FormatError::BadRequest);
    }
    if record.intent.is_empty() {
        return Err(FormatError::BadIntent);
    }
    if record.members.is_empty() {
        return Err(FormatError::EmptyMembers);
    }
    let mut keys = BTreeSet::new();
    for member in &record.members {
        if member.key.is_empty() || member.value.is_empty() {
            return Err(FormatError::BadField);
        }
        if !keys.insert(member.key.as_str()) {
            return Err(FormatError::DuplicateKey);
        }
    }
    Ok(())
}

fn validate_unit(unit: &Unit) -> Result<(), FormatError> {
    if unit.domain.is_empty() {
        return Err(FormatError::BadDomain);
    }
    if unit.records.is_empty() {
        return Err(FormatError::BadCount);
    }
    let mut requests = BTreeSet::new();
    let mut previous: Option<Ordinal> = None;
    for record in &unit.records {
        validate_record(record)?;
        if !requests.insert(record.request.as_str()) {
            return Err(FormatError::DuplicateRequest);
        }
        if let Some(seq) = previous
            && record.seq <= seq
        {
            return Err(FormatError::BadSeq);
        }
        previous = Some(record.seq);
    }
    Ok(())
}

pub fn logical_digest(
    domain: &str,
    segment: Ordinal,
    records: &[Record],
) -> Result<[u8; 32], FormatError> {
    if domain.is_empty() || records.is_empty() {
        return Err(FormatError::BadCount);
    }
    let mut previous: Option<Ordinal> = None;
    for record in records {
        validate_record(record)?;
        if let Some(seq) = previous
            && record.seq <= seq
        {
            return Err(FormatError::BadSeq);
        }
        previous = Some(record.seq);
    }
    let mut out = Vec::new();
    put_str(domain, &mut out);
    put_varint(segment.0, &mut out);
    put_varint(records.len() as u128, &mut out);
    for record in records {
        put_varint(record.seq.0, &mut out);
        put_str(&record.request, &mut out);
        put_str(&record.intent, &mut out);
        put_varint(record.members.len() as u128, &mut out);
        for member in &record.members {
            put_str(&member.key, &mut out);
            put_str(&member.value, &mut out);
        }
    }
    Ok(sha256(&out))
}

fn encode_v1(records: &[Record]) -> Result<Vec<u8>, FormatError> {
    let mut out = b"V1\n".to_vec();
    for record in records {
        if !safe_v1(&record.request) {
            return Err(FormatError::BadRequest);
        }
        if !safe_v1(&record.intent) {
            return Err(FormatError::BadIntent);
        }
        out.extend_from_slice(record.seq.0.to_string().as_bytes());
        out.push(b'|');
        out.extend_from_slice(record.request.as_bytes());
        out.push(b'|');
        out.extend_from_slice(record.intent.as_bytes());
        out.push(b'|');
        for (index, member) in record.members.iter().enumerate() {
            if !safe_v1(&member.key) || !safe_v1(&member.value) {
                return Err(FormatError::BadField);
            }
            if index > 0 {
                out.push(b';');
            }
            out.extend_from_slice(member.key.as_bytes());
            out.push(b'=');
            out.extend_from_slice(member.value.as_bytes());
        }
        out.push(b'\n');
    }
    Ok(out)
}

fn decode_v1(payload: &[u8], count: usize) -> Result<Vec<Record>, FormatError> {
    let rest = payload.strip_prefix(b"V1\n").ok_or(FormatError::BadText)?;
    let body = rest.strip_suffix(b"\n").ok_or(FormatError::BadText)?;
    if body.is_empty() {
        return Err(FormatError::BadCount);
    }
    let lines: Vec<&[u8]> = body.split(|byte| *byte == b'\n').collect();
    if lines.len() != count {
        return Err(FormatError::BadCount);
    }
    let mut records = Vec::with_capacity(count);
    for line in lines {
        let text = std::str::from_utf8(line).map_err(|_| FormatError::BadText)?;
        let parts: Vec<&str> = text.split('|').collect();
        if parts.len() != 4 {
            return Err(FormatError::BadText);
        }
        let seq_text = parts[0];
        if seq_text.is_empty() || (seq_text.len() > 1 && seq_text.starts_with('0')) {
            return Err(FormatError::BadSeq);
        }
        let seq_value: u128 = seq_text.parse().map_err(|_| FormatError::BadSeq)?;
        if seq_value.to_string() != seq_text {
            return Err(FormatError::BadSeq);
        }
        let request = parts[1];
        let intent = parts[2];
        if !safe_v1(request) {
            return Err(FormatError::BadRequest);
        }
        if !safe_v1(intent) {
            return Err(FormatError::BadIntent);
        }
        let member_text = parts[3];
        if member_text.is_empty() {
            return Err(FormatError::EmptyMembers);
        }
        let mut members = Vec::new();
        for field in member_text.split(';') {
            let (key, value) = field.split_once('=').ok_or(FormatError::BadField)?;
            if value.contains('=') || !safe_v1(key) || !safe_v1(value) {
                return Err(FormatError::BadField);
            }
            members.push(Member {
                key: key.to_owned(),
                value: value.to_owned(),
            });
        }
        records.push(Record {
            seq: Ordinal(seq_value),
            request: request.to_owned(),
            intent: intent.to_owned(),
            members,
        });
    }
    Ok(records)
}

fn encode_v2(records: &[Record]) -> Vec<u8> {
    let mut out = b"V2".to_vec();
    for record in records {
        put_varint(record.seq.0, &mut out);
        put_str(&record.request, &mut out);
        put_str(&record.intent, &mut out);
        put_varint(record.members.len() as u128, &mut out);
        for member in &record.members {
            put_str(&member.key, &mut out);
            put_str(&member.value, &mut out);
        }
    }
    out
}

fn decode_v2(payload: &[u8], count: usize) -> Result<Vec<Record>, FormatError> {
    if !payload.starts_with(b"V2") {
        return Err(FormatError::BadText);
    }
    let mut at = 2;
    let mut records = Vec::with_capacity(count);
    for _ in 0..count {
        let seq = Ordinal(get_varint(payload, &mut at)?);
        let request = get_str(payload, &mut at)?;
        let intent = get_str(payload, &mut at)?;
        let member_count = usize::try_from(get_varint(payload, &mut at)?)
            .map_err(|_| FormatError::Codec(CodecError::Overflow))?;
        if member_count == 0 || member_count > 1_000_000 {
            return Err(FormatError::EmptyMembers);
        }
        let mut members = Vec::with_capacity(member_count);
        for _ in 0..member_count {
            let key = get_str(payload, &mut at)?;
            let value = get_str(payload, &mut at)?;
            members.push(Member { key, value });
        }
        records.push(Record {
            seq,
            request,
            intent,
            members,
        });
    }
    if at != payload.len() {
        return Err(FormatError::Trailing);
    }
    Ok(records)
}

impl Unit {
    pub fn encode(&self) -> Result<(Vec<u8>, [u8; 32]), FormatError> {
        validate_unit(self)?;
        let payload = match self.format {
            Format::V1 => encode_v1(&self.records)?,
            Format::V2 => encode_v2(&self.records),
        };
        let payload_digest = sha256(&payload);
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.push(ENV_VERSION);
        out.push(self.format as u8);
        put_str(&self.domain, &mut out);
        put_varint(self.segment.0, &mut out);
        put_varint(self.records.len() as u128, &mut out);
        put_varint(payload.len() as u128, &mut out);
        out.extend_from_slice(&payload_digest);
        out.extend_from_slice(&payload);
        let digest = sha256(&out);
        Ok((out, digest))
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, FormatError> {
        if bytes.len() < 5 || &bytes[..4] != MAGIC {
            return Err(FormatError::BadMagic);
        }
        let mut at = 4;
        if bytes[at] != ENV_VERSION {
            return Err(FormatError::BadVersion);
        }
        at += 1;
        let format_byte = *bytes.get(at).ok_or(FormatError::BadFormat)?;
        at += 1;
        let format = Format::from_byte(format_byte).ok_or(FormatError::BadFormat)?;
        let domain = get_str(bytes, &mut at)?;
        if domain.is_empty() {
            return Err(FormatError::BadDomain);
        }
        let segment = Ordinal(get_varint(bytes, &mut at)?);
        let count = usize::try_from(get_varint(bytes, &mut at)?)
            .map_err(|_| FormatError::Codec(CodecError::Overflow))?;
        if count == 0 || count > 1_000_000 {
            return Err(FormatError::BadCount);
        }
        let payload_len = usize::try_from(get_varint(bytes, &mut at)?)
            .map_err(|_| FormatError::Codec(CodecError::Overflow))?;
        let digest_end = at.checked_add(32).ok_or(FormatError::Truncated)?;
        if digest_end > bytes.len() {
            return Err(FormatError::Truncated);
        }
        let payload_digest = &bytes[at..digest_end];
        at = digest_end;
        let end = at.checked_add(payload_len).ok_or(FormatError::Truncated)?;
        if end > bytes.len() {
            return Err(FormatError::Truncated);
        }
        if end != bytes.len() {
            return Err(FormatError::Trailing);
        }
        let payload = &bytes[at..end];
        if sha256(payload).as_slice() != payload_digest {
            return Err(FormatError::BadDigest);
        }
        let records = match format {
            Format::V1 => decode_v1(payload, count)?,
            Format::V2 => decode_v2(payload, count)?,
        };
        let unit = Unit {
            domain,
            segment,
            format,
            records,
        };
        validate_unit(&unit)?;
        Ok(unit)
    }
}
