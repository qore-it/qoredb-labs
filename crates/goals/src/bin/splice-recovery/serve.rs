//! Direct splice, ordered range descriptors and layout serving paths.

use crate::model::{Check, Layout};
use crate::store::{self, Meter, Result as StoreResult};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::ingress::BODY_BYTES;
use qoredb_goals::splice::Edit;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub kind: String,
    pub count: u32,
    pub offsets_sha256: String,
    pub first: u32,
    pub last: u32,
}

impl Answer {
    pub fn of(bytes: &[u8]) -> Check<Self> {
        if bytes.len() != BODY_BYTES {
            return Err("incomplete content".into());
        }
        let offsets = offsets(bytes);
        let count = offsets.len() as u32;
        let (first, last) = match (offsets.first(), offsets.last()) {
            (Some(first), Some(last)) => (*first, *last),
            _ => (0, 0),
        };
        Ok(Self {
            kind: if count == 0 { "Miss" } else { "Match" }.into(),
            count,
            offsets_sha256: offsets_sha256(&offsets),
            first,
            last,
        })
    }
    pub fn unknown(reason: &str) -> Self {
        Self {
            kind: "Unknown".into(),
            count: 0,
            offsets_sha256: sha256_hex(reason.as_bytes()),
            first: 0,
            last: 0,
        }
    }
}

pub fn sha256_of<T: Serialize>(value: &T) -> String {
    sha256_hex(&serde_json::to_vec(value).expect("value serializes"))
}

pub fn offsets(bytes: &[u8]) -> Vec<u32> {
    (2..bytes.len())
        .filter(|&i| &bytes[i - 2..i + 1] == b"aba")
        .map(|i| (i - 2) as u32)
        .collect()
}

pub fn offsets_sha256(found: &[u32]) -> String {
    let mut raw = Vec::with_capacity(found.len() * 4);
    for offset in found {
        raw.extend_from_slice(&offset.to_le_bytes());
    }
    sha256_hex(&raw)
}

pub fn count_aba(bytes: &[u8]) -> u32 {
    offsets(bytes).len() as u32
}

fn checked(edits: &[Edit], base_len: u32) -> Check<()> {
    let mut cursor = 0u32;
    for edit in edits {
        let end = edit
            .at
            .checked_add(edit.remove)
            .ok_or("edit range overflows")?;
        if edit.at < cursor {
            return Err("edits are unsorted, duplicated or overlapping".into());
        }
        if end > base_len {
            return Err("edit removes beyond the base".into());
        }
        cursor = end;
    }
    Ok(())
}

/// Independently apply the caller's edits against the original base coordinates.
pub fn splice(base: &[u8], edits: &[Edit]) -> Check<Vec<u8>> {
    checked(edits, base.len() as u32)?;
    let mut out = Vec::with_capacity(base.len());
    let mut cursor = 0usize;
    for edit in edits {
        out.extend_from_slice(&base[cursor..edit.at as usize]);
        out.extend_from_slice(&edit.insert);
        cursor = edit.at as usize + edit.remove as usize;
    }
    out.extend_from_slice(&base[cursor..]);
    Ok(out)
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Segment {
    pub base_start: Option<u32>,
    pub base_len: u32,
    pub literal: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Descriptor {
    pub schema: String,
    pub layout: String,
    pub page: u32,
    pub base_len: u32,
    pub base_sha256: String,
    pub content_len: u32,
    pub content_sha256: String,
    pub segments: Vec<Segment>,
}

/// Ordered direct range descriptors over base slices plus literals.
pub fn descriptor(base: &[u8], page: u32, edits: &[Edit]) -> Check<Descriptor> {
    checked(edits, base.len() as u32)?;
    let content = splice(base, edits)?;
    let mut segments = Vec::with_capacity(edits.len() * 2 + 1);
    let mut cursor = 0u32;
    for edit in edits {
        if edit.at > cursor {
            segments.push(Segment {
                base_start: Some(cursor),
                base_len: edit.at - cursor,
                literal: None,
            });
        }
        if !edit.insert.is_empty() {
            segments.push(Segment {
                base_start: None,
                base_len: edit.insert.len() as u32,
                literal: Some(store::hex(&edit.insert)),
            });
        }
        cursor = edit.at + edit.remove;
    }
    if cursor < base.len() as u32 {
        segments.push(Segment {
            base_start: Some(cursor),
            base_len: base.len() as u32 - cursor,
            literal: None,
        });
    }
    Ok(Descriptor {
        schema: "qoredb-splice/descriptor/v1".into(),
        layout: "Tree".into(),
        page,
        base_len: base.len() as u32,
        base_sha256: sha256_hex(base),
        content_len: content.len() as u32,
        content_sha256: sha256_hex(&content),
        segments,
    })
}

/// Assemble the target from persisted descriptors alone. No edit is replayed.
pub fn serve_descriptor(
    descriptor: &Descriptor,
    base_path: &Path,
    meter: &mut Meter,
) -> StoreResult<(Vec<u8>, u64)> {
    if descriptor.schema != "qoredb-splice/descriptor/v1" {
        return Err("wrong descriptor schema".into());
    }
    if std::fs::metadata(base_path)?.len() != descriptor.base_len as u64 {
        return Err("descriptor does not bind this base length".into());
    }
    let mut out = Vec::with_capacity(descriptor.content_len as usize);
    let mut opened = 0u64;
    for segment in &descriptor.segments {
        match (segment.base_start, segment.literal.as_deref()) {
            (Some(start), None) => {
                let bytes = meter.read_at(base_path, start as u64, segment.base_len as usize)?;
                out.extend_from_slice(&bytes);
                opened += bytes.len() as u64;
            }
            (None, Some(text)) => {
                let literal = store::unhex(text)?;
                if literal.len() != segment.base_len as usize {
                    return Err("literal length differs from the descriptor".into());
                }
                out.extend_from_slice(&literal);
                opened += literal.len() as u64;
            }
            _ => return Err("segment must be a base slice or a literal".into()),
        }
    }
    if out.len() != descriptor.content_len as usize || sha256_hex(&out) != descriptor.content_sha256
    {
        return Err("descriptor does not reproduce its committed content".into());
    }
    Ok((out, opened))
}

pub struct Site<'a> {
    pub base: &'a Path,
    pub descriptor: &'a Path,
    pub image: &'a Path,
}

pub struct Served {
    pub bytes: Vec<u8>,
    pub answer: Answer,
    pub opened_bytes: u64,
    pub replay: u64,
}

/// Serve one layout from its own durable representation.
pub fn serve(
    layout: Layout,
    base_len: u32,
    edits: &[Edit],
    site: Site<'_>,
    meter: &mut Meter,
) -> StoreResult<Served> {
    let (bytes, opened_bytes, replay) = match layout {
        Layout::Log => {
            let base = meter.read(site.base)?;
            if base.len() != base_len as usize {
                return Err("base length changed".into());
            }
            let bytes = splice(&base, edits).map_err(|error| format!("log replay: {error}"))?;
            (bytes, base.len() as u64, edits.len() as u64)
        }
        Layout::Tree => {
            let parsed: Descriptor = store::parse(&meter.read(site.descriptor)?)?;
            let (bytes, opened) = serve_descriptor(&parsed, site.base, meter)?;
            (bytes, opened, 0)
        }
        Layout::Image => {
            let bytes = meter.read(site.image)?;
            let opened = bytes.len() as u64;
            (bytes, opened, 0)
        }
    };
    let answer = Answer::of(&bytes).map_err(|error| error.to_string())?;
    Ok(Served {
        bytes,
        answer,
        opened_bytes,
        replay,
    })
}
