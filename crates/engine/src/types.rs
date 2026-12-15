use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

pub const MAX_ID_BYTES: usize = 256;
pub const MAX_VALUE_BYTES: usize = 1024 * 1024;
pub const MAX_BATCH_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_MUTATIONS: usize = 256;
pub const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_INPUT_LINE_BYTES: usize = 8 * 1024 * 1024;
pub(crate) const MAX_RETURN_BYTES: usize = 32 * 1024 * 1024;
pub(crate) const MAX_EXAMINED: usize = 1024;

#[derive(Clone, Copy, Debug)]
pub struct StoreOptions {
    pub cache_bytes: usize,
}

impl Default for StoreOptions {
    fn default() -> Self {
        Self {
            cache_bytes: 64 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryMode {
    Scan,
    AllocatorSnapshot,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenObservation {
    pub backend_open_ns: u64,
    pub schema_check_ns: u64,
    /// Progress callbacks from the pinned backend's full-repair path, not pages.
    pub full_repair_callbacks: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StoreId(pub [u8; 16]);

impl fmt::Display for StoreId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreInfo {
    pub store_id: StoreId,
    pub head: u64,
    pub events: u64,
    pub logical_payload_bytes: u64,
    pub stored_frame_bytes: u64,
    pub recovery_mode: RecoveryMode,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cut {
    pub store_id: StoreId,
    pub sequence: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionId {
    pub transaction: u64,
    pub ordinal: u16,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommitRequest {
    pub request_id: String,
    pub mutations: Vec<Mutation>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mutation {
    pub entity: String,
    pub event_time: Option<i64>,
    pub operation: Operation,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    Put { payload: String },
    Delete { reason: String },
    Restore { payload: String },
}

impl Operation {
    pub fn payload(&self) -> Option<&str> {
        match self {
            Self::Put { payload } | Self::Restore { payload } => Some(payload),
            Self::Delete { .. } => None,
        }
    }

    pub(crate) fn body_bytes(&self) -> usize {
        match self {
            Self::Delete { reason } => reason.len(),
            Self::Put { payload } | Self::Restore { payload } => payload.len(),
        }
    }

    pub fn is_deleted(&self) -> bool {
        matches!(self, Self::Delete { .. })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Version {
    pub id: VersionId,
    pub entity: String,
    pub event_time: Option<i64>,
    pub predecessor: Option<VersionId>,
    pub prior_live: Option<VersionId>,
    pub operation: Operation,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transaction {
    pub store_id: StoreId,
    pub sequence: u64,
    pub request_id: String,
    pub events: Vec<Version>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub store_id: StoreId,
    pub sequence: u64,
    pub events: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Selector {
    Latest,
    Oldest,
    Exact(VersionId),
    EventTime(i64),
}

impl Selector {
    pub(crate) fn label(self) -> String {
        match self {
            Self::Latest => "latest".into(),
            Self::Oldest => "oldest".into(),
            Self::EventTime(t) => format!("event-time:{t}"),
            Self::Exact(id) => format!("exact:{}:{}", id.transaction, id.ordinal),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PageLimits {
    pub rows: usize,
    pub bytes: usize,
    pub examined: usize,
}

impl Default for PageLimits {
    fn default() -> Self {
        Self {
            rows: 64,
            bytes: MAX_FRAME_BYTES,
            examined: 256,
        }
    }
}

impl PageLimits {
    pub(crate) fn validate(self) -> Result<()> {
        if !(1..=MAX_MUTATIONS).contains(&self.rows)
            || !(1..=MAX_RETURN_BYTES).contains(&self.bytes)
            || !(1..=MAX_EXAMINED).contains(&self.examined)
        {
            return Err(Error::Invalid(
                "invalid row, byte or examined-work page budget",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
pub struct Page<T, Cursor> {
    pub cut: Cut,
    pub items: Vec<T>,
    pub next: Option<Cursor>,
    pub examined: usize,
    pub decoded_bytes: usize,
}

pub(crate) fn validate_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > MAX_ID_BYTES {
        return Err(Error::Invalid("IDs must have 1..=256 UTF-8 bytes"));
    }
    Ok(())
}
