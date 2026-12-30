//! Schema, canonical selector/token codecs and shared refusal/work types.

use super::codec::{CodecError, Ordinal, get_str, get_varint, put_str, put_varint};
use super::format::{Format, FormatError};
use serde::Serialize;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

pub const DOMAIN: &str = "qoredb-rollover-domain/v1";
pub const RUN_SIZE: u128 = 3;

const POINTER_MAGIC: &[u8; 4] = b"RLPT";
const POINTER_VERSION: u8 = 1;
const SELECTOR_MAGIC: &[u8; 4] = b"RLSD";
const SELECTOR_VERSION: u8 = 1;
const TOKEN_MAGIC: &[u8; 4] = b"RLTK";
const TOKEN_VERSION: u8 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Io(ErrorKind),
    Format(FormatError),
    Codec(CodecError),
    WrongDomain,
    BadMagic,
    BadVersion,
    BadPointer,
    BadSelector,
    BadFormat,
    BadToken,
    InvalidPath,
    Gap,
    BeyondHead,
    MissingSelector,
    MissingSelectedFile(String),
    DigestMismatch,
    WrongSegment,
    WrongFormat,
    WrongCount,
    BadOrder,
    ContentMismatch,
    WrongNode,
    WrongLevel,
    WrongPrefix,
    LogicalDigestMismatch,
    StaleSelection,
    StaleToken,
    ForeignToken,
    ChangedIntent(String),
    RequestNotFound,
    FixedCapacityFull,
    FixedOrdinalAlias,
    Overflow,
}

impl From<FormatError> for Refusal {
    fn from(error: FormatError) -> Self {
        Self::Format(error)
    }
}

impl From<CodecError> for Refusal {
    fn from(error: CodecError) -> Self {
        Self::Codec(error)
    }
}

impl From<std::io::Error> for Refusal {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.kind())
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Work {
    pub pointer_reads: u64,
    pub pointer_bytes_read: u64,
    pub pointer_writes: u64,
    pub pointer_bytes_written: u64,
    pub selector_reads: u64,
    pub selector_bytes_read: u64,
    pub selector_writes: u64,
    pub selector_bytes_written: u64,
    pub unit_reads: u64,
    pub unit_bytes_read: u64,
    pub unit_writes: u64,
    pub unit_bytes_written: u64,
    pub records_decoded: u64,
    pub selections: u64,
    pub failed_selections: u64,
    pub retirements: u64,
    pub request_lookups: u64,
}

impl Work {
    pub fn add(&mut self, other: &Self) {
        self.pointer_reads += other.pointer_reads;
        self.pointer_bytes_read += other.pointer_bytes_read;
        self.pointer_writes += other.pointer_writes;
        self.pointer_bytes_written += other.pointer_bytes_written;
        self.selector_reads += other.selector_reads;
        self.selector_bytes_read += other.selector_bytes_read;
        self.selector_writes += other.selector_writes;
        self.selector_bytes_written += other.selector_bytes_written;
        self.unit_reads += other.unit_reads;
        self.unit_bytes_read += other.unit_bytes_read;
        self.unit_writes += other.unit_writes;
        self.unit_bytes_written += other.unit_bytes_written;
        self.records_decoded += other.records_decoded;
        self.selections += other.selections;
        self.failed_selections += other.failed_selections;
        self.retirements += other.retirements;
        self.request_lookups += other.request_lookups;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitDesc {
    pub segment: Ordinal,
    pub format: Format,
    pub path: String,
    pub digest: [u8; 32],
    pub bytes: u64,
    pub records: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selector {
    pub revision: u64,
    pub domain: String,
    pub units: Vec<UnitDesc>,
}

pub fn safe_relative(path: &str) -> Option<PathBuf> {
    if path.is_empty() {
        return None;
    }
    let parsed = Path::new(path);
    if !parsed
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
    {
        return None;
    }
    Some(parsed.to_path_buf())
}

pub fn first_seq(segment: Ordinal) -> Result<Ordinal, Refusal> {
    segment.checked_mul(RUN_SIZE).ok_or(Refusal::Overflow)
}

pub fn locate(seq: Ordinal) -> (Ordinal, u128) {
    (Ordinal(seq.0 / RUN_SIZE), seq.0 % RUN_SIZE)
}

impl Selector {
    pub fn validate(&self, domain: &str, expected_len: Option<usize>) -> Result<(), Refusal> {
        if self.revision == 0 {
            return Err(Refusal::BadSelector);
        }
        if self.domain != domain {
            return Err(Refusal::WrongDomain);
        }
        if self.units.is_empty() {
            return Err(Refusal::BadSelector);
        }
        let mut total = Ordinal::ZERO;
        let last_index = self.units.len() - 1;
        for (index, desc) in self.units.iter().enumerate() {
            if desc.segment.0 != index as u128 {
                return Err(Refusal::Gap);
            }
            if safe_relative(&desc.path).is_none() {
                return Err(Refusal::InvalidPath);
            }
            if desc.bytes == 0 || desc.records == 0 || desc.records > RUN_SIZE as u64 {
                return Err(Refusal::WrongCount);
            }
            if index != last_index && desc.records != RUN_SIZE as u64 {
                return Err(Refusal::WrongCount);
            }
            let start = first_seq(desc.segment)?;
            start
                .checked_add(desc.records as u128)
                .ok_or(Refusal::Overflow)?;
            total = total
                .checked_add(desc.records as u128)
                .ok_or(Refusal::Overflow)?;
        }
        if let Some(len) = expected_len
            && total.0 != len as u128
        {
            return Err(Refusal::WrongCount);
        }
        Ok(())
    }

    pub fn head(&self) -> Ordinal {
        let mut total = Ordinal::ZERO;
        for desc in &self.units {
            total = total
                .checked_add(desc.records as u128)
                .expect("validated selector head fits u128");
        }
        total
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(SELECTOR_MAGIC);
        out.push(SELECTOR_VERSION);
        put_str(&self.domain, &mut out);
        put_varint(self.revision as u128, &mut out);
        put_varint(self.units.len() as u128, &mut out);
        for desc in &self.units {
            put_varint(desc.segment.0, &mut out);
            out.push(desc.format as u8);
            put_str(&desc.path, &mut out);
            out.extend_from_slice(&desc.digest);
            put_varint(desc.bytes as u128, &mut out);
            put_varint(desc.records as u128, &mut out);
        }
        out
    }

    pub fn decode(bytes: &[u8], expected_revision: u64) -> Result<Self, Refusal> {
        if bytes.len() < 5 || &bytes[..4] != SELECTOR_MAGIC {
            return Err(Refusal::BadMagic);
        }
        let mut at = 4;
        if bytes[at] != SELECTOR_VERSION {
            return Err(Refusal::BadVersion);
        }
        at += 1;
        let domain = get_str(bytes, &mut at)?;
        if domain.is_empty() {
            return Err(Refusal::BadSelector);
        }
        let revision = u64::try_from(get_varint(bytes, &mut at)?).map_err(|_| Refusal::Overflow)?;
        if revision != expected_revision || revision == 0 {
            return Err(Refusal::StaleSelection);
        }
        let count = usize::try_from(get_varint(bytes, &mut at)?).map_err(|_| Refusal::Overflow)?;
        if count == 0 || count > 1_000_000 {
            return Err(Refusal::BadSelector);
        }
        let mut units = Vec::with_capacity(count);
        let mut previous: Option<u128> = None;
        for _ in 0..count {
            let segment = Ordinal(get_varint(bytes, &mut at)?);
            if let Some(last) = previous
                && segment.0 <= last
            {
                return Err(Refusal::BadOrder);
            }
            previous = Some(segment.0);
            let format_byte = *bytes.get(at).ok_or(Refusal::BadSelector)?;
            at += 1;
            let format = Format::from_byte(format_byte).ok_or(Refusal::BadFormat)?;
            let path = get_str(bytes, &mut at)?;
            let digest_end = at.checked_add(32).ok_or(Refusal::BadSelector)?;
            if digest_end > bytes.len() {
                return Err(Refusal::BadSelector);
            }
            let mut digest = [0u8; 32];
            digest.copy_from_slice(&bytes[at..digest_end]);
            at = digest_end;
            let bytes_len =
                u64::try_from(get_varint(bytes, &mut at)?).map_err(|_| Refusal::Overflow)?;
            let records =
                u64::try_from(get_varint(bytes, &mut at)?).map_err(|_| Refusal::Overflow)?;
            units.push(UnitDesc {
                segment,
                format,
                path,
                digest,
                bytes: bytes_len,
                records,
            });
        }
        if at != bytes.len() {
            return Err(Refusal::BadSelector);
        }
        Ok(Self {
            revision,
            domain,
            units,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub domain: String,
    pub next_seq: Ordinal,
}

impl Token {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(TOKEN_MAGIC);
        out.push(TOKEN_VERSION);
        put_str(&self.domain, &mut out);
        put_varint(self.next_seq.0, &mut out);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Refusal> {
        if bytes.len() < 5 || &bytes[..4] != TOKEN_MAGIC {
            return Err(Refusal::BadMagic);
        }
        let mut at = 4;
        if bytes[at] != TOKEN_VERSION {
            return Err(Refusal::BadVersion);
        }
        at += 1;
        let domain = get_str(bytes, &mut at)?;
        if domain.is_empty() {
            return Err(Refusal::BadToken);
        }
        let next_seq = Ordinal(get_varint(bytes, &mut at)?);
        if at != bytes.len() {
            return Err(Refusal::BadToken);
        }
        Ok(Self { domain, next_seq })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    pub domain: String,
    pub through: Ordinal,
}

pub fn encode_pointer(revision: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(POINTER_MAGIC);
    bytes.push(POINTER_VERSION);
    put_varint(revision as u128, &mut bytes);
    bytes
}

pub fn decode_pointer(bytes: &[u8]) -> Result<u64, Refusal> {
    if bytes.len() < 5 || &bytes[..4] != POINTER_MAGIC {
        return Err(Refusal::BadPointer);
    }
    let mut at = 4;
    if bytes[at] != POINTER_VERSION {
        return Err(Refusal::BadPointer);
    }
    at += 1;
    let revision = u64::try_from(get_varint(bytes, &mut at)?).map_err(|_| Refusal::BadPointer)?;
    if at != bytes.len() || revision == 0 {
        return Err(Refusal::BadPointer);
    }
    Ok(revision)
}
