//! Attempt bindings, striped fragments and strict assembly checks.

use super::history::WindowRecord;
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};

pub const MAX_RECORD_BYTES: usize = 8 * 1024 * 1024;
pub const RECORD_SCHEMA: &str = "qoredb-goals/stripes-window/v1";
pub const MAX_RECORD_ENTRIES: usize = 8;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AttemptBinding {
    pub attempt: u64,
    pub domain: u64,
    pub term: u64,
    pub parent: u64,
    pub policy: u64,
    pub stripes: u8,
    pub total: u32,
    pub record_sha256: String,
}

impl AttemptBinding {
    pub fn validate(&self) -> bool {
        self.attempt != 0
            && self.domain != 0
            && self.term != 0
            && self.stripes >= 3
            && self.total != 0
            && usize::try_from(self.total).is_ok_and(|total| total <= MAX_RECORD_BYTES)
            && self.record_sha256.len() == 64
            && self
                .record_sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
    }

    pub fn fits_record(&self, record: &WindowRecord) -> bool {
        record.schema == RECORD_SCHEMA
            && !record.entries.is_empty()
            && record.entries.len() <= MAX_RECORD_ENTRIES
            && record.domain == self.domain
            && record.term == self.term
            && record.parent == self.parent
            && record.policy == self.policy
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Fragment {
    pub binding: AttemptBinding,
    pub stripe: u8,
    pub offset: u32,
    pub total: u32,
    pub digest: String,
    pub payload: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct SplitVote {
    pub binding: AttemptBinding,
    pub fragments: Vec<Fragment>,
    pub record: WindowRecord,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SplitError {
    Limit,
    Corrupt,
    Missing,
    Mismatch,
}

pub fn split(record: &WindowRecord, attempt: u64, stripes: usize) -> Result<SplitVote, SplitError> {
    if !(3..=u8::MAX as usize).contains(&stripes)
        || attempt == 0
        || record.domain == 0
        || record.term == 0
        || record.entries.is_empty()
        || record.entries.len() > MAX_RECORD_ENTRIES
        || record.schema != RECORD_SCHEMA
    {
        return Err(SplitError::Limit);
    }
    let bytes = serde_json::to_vec(record).map_err(|_| SplitError::Corrupt)?;
    if bytes.is_empty() || bytes.len() > MAX_RECORD_BYTES || bytes.len() < stripes {
        return Err(SplitError::Limit);
    }
    let total = u32::try_from(bytes.len()).map_err(|_| SplitError::Limit)?;
    let binding = AttemptBinding {
        attempt,
        domain: record.domain,
        term: record.term,
        parent: record.parent,
        policy: record.policy,
        stripes: stripes as u8,
        total,
        record_sha256: sha256_hex(&bytes),
    };
    if !binding.validate() {
        return Err(SplitError::Corrupt);
    }
    let width = bytes.len().div_ceil(stripes);
    let mut fragments = Vec::with_capacity(stripes);
    for stripe in 0..stripes {
        let start = stripe * width;
        let end = (start + width).min(bytes.len());
        if start >= end || end > bytes.len() {
            return Err(SplitError::Limit);
        }
        let offset = u32::try_from(start).map_err(|_| SplitError::Limit)?;
        let payload = bytes[start..end].to_vec();
        fragments.push(Fragment {
            binding: binding.clone(),
            stripe: stripe as u8,
            offset,
            total,
            digest: sha256_hex(&payload),
            payload,
        });
    }
    let slots = fragments.iter().map(Some).collect::<Vec<_>>();
    let decoded = assemble(&slots, &binding)?;
    if decoded != *record {
        return Err(SplitError::Mismatch);
    }
    Ok(SplitVote {
        binding,
        fragments,
        record: record.clone(),
    })
}

pub fn assemble(
    fragments: &[Option<&Fragment>],
    binding: &AttemptBinding,
) -> Result<WindowRecord, SplitError> {
    if !binding.validate() {
        return Err(SplitError::Corrupt);
    }
    let stripes = binding.stripes as usize;
    if fragments.len() != stripes {
        return Err(SplitError::Mismatch);
    }
    let total = usize::try_from(binding.total).map_err(|_| SplitError::Limit)?;
    if total == 0 || total > MAX_RECORD_BYTES {
        return Err(SplitError::Limit);
    }
    let mut bytes = Vec::new();
    let mut offset = 0usize;
    for (index, slot) in fragments.iter().enumerate() {
        let fragment = slot.ok_or(SplitError::Missing)?;
        let payload_len = fragment.payload.len();
        let remaining = total.checked_sub(offset).ok_or(SplitError::Corrupt)?;
        if fragment.binding != *binding
            || fragment.stripe as usize != index
            || usize::try_from(fragment.offset).ok() != Some(offset)
            || fragment.total != binding.total
            || payload_len == 0
            || payload_len > remaining
            || fragment.digest.len() != 64
            || sha256_hex(&fragment.payload) != fragment.digest
        {
            return Err(SplitError::Corrupt);
        }
        offset = offset.checked_add(payload_len).ok_or(SplitError::Limit)?;
        bytes.extend_from_slice(&fragment.payload);
    }
    if offset != total || bytes.len() != total || sha256_hex(&bytes) != binding.record_sha256 {
        return Err(SplitError::Corrupt);
    }
    let record: WindowRecord = serde_json::from_slice(&bytes).map_err(|_| SplitError::Corrupt)?;
    if !binding.fits_record(&record) {
        return Err(SplitError::Mismatch);
    }
    Ok(record)
}

pub fn matches_bound_record(record: &WindowRecord, binding: &AttemptBinding) -> bool {
    binding.validate()
        && binding.fits_record(record)
        && serde_json::to_vec(record).ok().is_some_and(|bytes| {
            bytes.len() == binding.total as usize && sha256_hex(&bytes) == binding.record_sha256
        })
}
