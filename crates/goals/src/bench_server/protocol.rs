//! The service wire protocol: persistent Unix stream, one 4-byte big-endian
//! length followed by UTF-8 JSON per request and reply. No initial hello.

use std::time::Duration;

use qoredb_goals::GoalError;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
mod wire;
pub use wire::Connection;

#[cfg(test)]
mod tests;

pub(crate) const VERSION: u64 = 1;
pub(crate) const MAX_REQUEST_BYTES: usize = 9 * 1024 * 1024;
pub(crate) const MAX_RESPONSE_BYTES: usize = 40 * 1024 * 1024;
pub(crate) const OP_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const PAGE_ROWS: usize = 64;
pub(crate) const PAGE_BYTES: usize = 8 * 1024 * 1024;
pub(crate) const PAGE_EXAMINED: usize = 256;
/// The engine's bound on decoded transaction frames per branch read.
pub(crate) const MAX_DECODED_BYTES: usize = 64 * 1024 * 1024;
/// The engine's bound on one external tier movement interval.
pub(crate) const MAX_TIER_MS: u64 = 60_000;
/// Whole-object reads: the old control that never extends frame coverage.
pub(crate) const TIER_READ_WHOLE: &str = "whole";
/// Verified frame-proof reads over the externally routed prefix.
pub(crate) const TIER_READ_FRAME: &str = "frame";
/// Durable proofs first, then a transient in-memory proof cache for the rest.
pub(crate) const TIER_READ_AUTO: &str = "auto";
/// Bounds for the transient cache budget; only `auto` accepts the flag.
pub(crate) const MIN_TIER_CACHE_BYTES: usize = 1;
pub(crate) const MAX_TIER_CACHE_BYTES: usize = 16_777_216;
pub(crate) const DEFAULT_TIER_CACHE_BYTES: usize = 1_048_576;
/// Bounds for the optional second-copy protection interval and prefix cap.
pub(crate) const MIN_MIRROR_MS: u64 = 1;
pub(crate) const MAX_MIRROR_MS: u64 = 60_000;
pub(crate) const DEFAULT_MIRROR_MS: u64 = 1_000;

/// An explicit mirror request: omitted values take the operator defaults.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MirrorOptions {
    pub interval_ms: Option<u64>,
    pub max_bytes: Option<u64>,
}

impl MirrorOptions {
    pub fn effective(self) -> Mirror {
        Mirror {
            interval_ms: self.interval_ms.unwrap_or(DEFAULT_MIRROR_MS),
            max_bytes: self.max_bytes.unwrap_or(u64::MAX),
        }
    }

    pub fn validate(self) -> bool {
        let mirror = self.effective();
        (MIN_MIRROR_MS..=MAX_MIRROR_MS).contains(&mirror.interval_ms) && mirror.max_bytes > 0
    }
}

pub(crate) fn tier_read_mode(text: &str) -> bool {
    matches!(text, TIER_READ_WHOLE | TIER_READ_FRAME | TIER_READ_AUTO)
}

/// Startup echo rule: an explicit mode must match exactly; no request accepts
/// the operator default `whole` or an older line that omits the field.
pub(crate) fn accept_tier_read(requested: Option<&str>, echoed: Option<&str>) -> bool {
    match requested {
        Some(mode) => echoed == Some(mode),
        None => echoed.is_none_or(|mode| mode == TIER_READ_WHOLE),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StoreId(pub [u8; 16]);

impl StoreId {
    pub fn hex(self) -> String {
        let mut out = String::with_capacity(32);
        for byte in self.0 {
            use std::fmt::Write as _;
            let _ = write!(out, "{byte:02x}");
        }
        out
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct StoreInfo {
    pub store_id: StoreId,
    pub head: u64,
    pub events: u64,
    pub logical_payload_bytes: u64,
    pub stored_frame_bytes: u64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ReadyLine {
    pub ready: bool,
    pub v: u64,
    pub store_id: StoreId,
    pub serial: bool,
    pub max_clients: usize,
    pub group_size: Option<usize>,
    pub maintenance: Option<Maintenance>,
    pub partition: Option<Partition>,
    pub tier: Option<Tier>,
    /// Absent or null on an older operator, or without a tier binding.
    #[serde(default)]
    pub tier_read: Option<String>,
    /// Effective transient cache budget; a number only for the `auto` mode.
    #[serde(default)]
    pub tier_cache_bytes: Option<usize>,
    /// The second-copy protection object; absent, null or omitted when disabled.
    #[serde(default)]
    pub mirror: Option<Mirror>,
    /// True only for the opt-in rotated triplicate pool; older lines omit it.
    #[serde(default)]
    pub tier_pool: Option<bool>,
    /// True only for the opt-in four-group coding; older lines omit it.
    #[serde(default)]
    pub tier_code: Option<bool>,
    /// True only for the opt-in compact frame codec; older lines omit it.
    #[serde(default)]
    pub compact_frames: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Maintenance {
    pub mode: String,
    pub rows: usize,
    pub interval_ms: u64,
}

/// Online sealing of consecutive main frame ranges while commits continue.
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Partition {
    pub rows: usize,
    pub hot_rows: u64,
    pub interval_ms: u64,
}

/// External placement of already sealed ranges into a supplied directory.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Tier {
    pub interval_ms: u64,
    pub paused: bool,
}

impl Default for Tier {
    fn default() -> Self {
        Self {
            interval_ms: 25,
            paused: false,
        }
    }
}

/// A second copy of the externally routed prefix, verified and renewed.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Mirror {
    pub interval_ms: u64,
    pub max_bytes: u64,
}

impl Default for Mirror {
    fn default() -> Self {
        Mirror {
            interval_ms: DEFAULT_MIRROR_MS,
            max_bytes: u64::MAX,
        }
    }
}

/// Startup agreement for the optional protection object. An unrequested
/// mirror accepts only its absence; a requested one must be echoed exactly,
/// so an older operator that omits the field is refused rather than silent.
pub(crate) fn accept_mirror(requested: Option<&Mirror>, echoed: Option<&Mirror>) -> bool {
    match requested {
        Some(mirror) => echoed == Some(mirror),
        None => echoed.is_none(),
    }
}

/// Missing legacy fields can confirm only a disabled feature.
pub(crate) fn accept_switch(requested: bool, echoed: Option<bool>) -> bool {
    requested == echoed.unwrap_or(false)
}

pub fn parse_ready(text: &str) -> Result<ReadyLine, GoalError> {
    let line: ReadyLine = serde_json::from_str(text)
        .map_err(|error| GoalError::Invalid(format!("readiness line is not valid: {error}")))?;
    if !line.ready || line.v != VERSION {
        return Err(GoalError::Invalid(
            "readiness line must report ready true and version 1".into(),
        ));
    }
    if let Some(tier) = &line.tier
        && !(1..=MAX_TIER_MS).contains(&tier.interval_ms)
    {
        return Err(GoalError::Invalid(
            "readiness tier interval is out of range".into(),
        ));
    }
    if let Some(mode) = &line.tier_read {
        if !tier_read_mode(mode) {
            return Err(GoalError::Invalid(
                "readiness tier_read is not whole, frame or auto".into(),
            ));
        }
        if line.tier.is_none() {
            return Err(GoalError::Invalid(
                "readiness reported tier_read without a tier binding".into(),
            ));
        }
        match mode.as_str() {
            TIER_READ_AUTO => {
                if !line
                    .tier_cache_bytes
                    .is_some_and(|n| (MIN_TIER_CACHE_BYTES..=MAX_TIER_CACHE_BYTES).contains(&n))
                {
                    return Err(GoalError::Invalid(
                        "readiness auto mode needs a bounded cache budget".into(),
                    ));
                }
            }
            _ if line.tier_cache_bytes.is_some() => {
                return Err(GoalError::Invalid(
                    "readiness reported a cache budget outside auto".into(),
                ));
            }
            _ => {}
        }
    } else if line.tier_cache_bytes.is_some() {
        return Err(GoalError::Invalid(
            "readiness reported a cache budget without a read mode".into(),
        ));
    }
    if let Some(mirror) = &line.mirror {
        if !(MIN_MIRROR_MS..=MAX_MIRROR_MS).contains(&mirror.interval_ms) || mirror.max_bytes == 0 {
            return Err(GoalError::Invalid(
                "readiness mirror interval or prefix cap is out of range".into(),
            ));
        }
        if line.tier.is_none() {
            return Err(GoalError::Invalid(
                "readiness reported a mirror without a tier binding".into(),
            ));
        }
    }
    if line.tier_pool == Some(true) && (line.tier.is_none() || line.mirror.is_some()) {
        return Err(GoalError::Invalid(
            "readiness reported a pool without a tier binding or with a mirror".into(),
        ));
    }
    if line.tier_code == Some(true) && line.tier.is_none() {
        return Err(GoalError::Invalid(
            "readiness reported coded groups without a tier binding".into(),
        ));
    }
    if line.tier_code == Some(true) && (line.tier_pool == Some(true) || line.mirror.is_some()) {
        return Err(GoalError::Invalid(
            "readiness reported coded groups with a pool or a mirror".into(),
        ));
    }
    if line.compact_frames == Some(true) && line.partition.is_none() {
        return Err(GoalError::Invalid(
            "readiness reported compact frames without partition rows".into(),
        ));
    }
    Ok(line)
}

/// Startup agreement for an optional tier, read mode and cache budget. A
/// request without a read mode accepts an older line that omits both fields.
pub(crate) fn accept_readiness(
    ready: &ReadyLine,
    tier: Option<&Tier>,
    tier_read: Option<&str>,
    tier_cache_bytes: Option<usize>,
    mirror: Option<&Mirror>,
) -> bool {
    if ready.tier.as_ref() != tier
        || !accept_tier_read(tier_read, ready.tier_read.as_deref())
        || !accept_mirror(mirror, ready.mirror.as_ref())
    {
        return false;
    }
    match tier_read {
        Some(TIER_READ_AUTO) => {
            ready.tier_cache_bytes == Some(tier_cache_bytes.unwrap_or(DEFAULT_TIER_CACHE_BYTES))
        }
        _ => tier_cache_bytes.is_none() && ready.tier_cache_bytes.is_none(),
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct CommitRequest {
    pub request_id: String,
    pub mutations: Vec<Mutation>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Mutation {
    pub entity: String,
    pub event_time: Option<i64>,
    pub operation: Operation,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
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
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub struct Receipt {
    pub store_id: StoreId,
    pub sequence: u64,
    pub events: u16,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct BranchCut {
    pub store_id: StoreId,
    pub branch: String,
    pub branch_id: StoreId,
    pub sequence: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct VersionId {
    pub transaction: u64,
    pub ordinal: u16,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Version {
    pub id: VersionId,
    pub entity: String,
    pub event_time: Option<i64>,
    pub predecessor: Option<VersionId>,
    pub prior_live: Option<VersionId>,
    pub operation: Operation,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct BranchVersion {
    pub origin: String,
    pub origin_id: StoreId,
    pub predecessor_origin: Option<String>,
    pub prior_live_origin: Option<String>,
    #[serde(flatten)]
    pub version: Version,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct BranchOrder {
    pub main: u64,
    pub serial: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct BranchTransaction {
    pub store_id: StoreId,
    pub origin: String,
    pub origin_id: StoreId,
    pub order: BranchOrder,
    pub sequence: u64,
    pub request_id: String,
    pub events: Vec<BranchVersion>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct BranchPage {
    pub cut: BranchCut,
    pub items: Vec<BranchTransaction>,
    pub next: Option<u64>,
    pub examined: usize,
    pub decoded_bytes: usize,
}

impl Connection {
    pub fn info(&mut self) -> Result<StoreInfo, GoalError> {
        self.typed(json!({"op": "info"}), "info")
    }

    pub fn commit(&mut self, request: &CommitRequest) -> Result<Receipt, GoalError> {
        self.typed(json!({"op": "commit", "request": request}), "commit")
    }

    pub fn pin(&mut self, at: Option<u64>) -> Result<BranchCut, GoalError> {
        self.typed(json!({"op": "pin", "branch": "main", "at": at}), "pin")
    }

    pub fn point(
        &mut self,
        cut: &BranchCut,
        entity: &str,
    ) -> Result<Option<BranchVersion>, GoalError> {
        self.typed(
            json!({"op": "point", "cut": cut, "entity": entity, "selector": "latest"}),
            "point",
        )
    }

    pub fn feed(&mut self, cut: &BranchCut, after: u64) -> Result<BranchPage, GoalError> {
        self.typed(
            json!({
                "op": "feed",
                "cut": cut,
                "after": after,
                "limits": {
                    "rows": PAGE_ROWS,
                    "bytes": PAGE_BYTES,
                    "examined": PAGE_EXAMINED,
                }
            }),
            "feed",
        )
    }

    /// The flat external-placement accounting object; the caller validates it.
    pub fn tier(&mut self) -> Result<Value, GoalError> {
        self.typed(json!({"op": "tier"}), "tier")
    }

    /// The flat verified frame-proof accounting object; the caller validates it.
    pub fn tier_reads(&mut self) -> Result<Value, GoalError> {
        self.typed(json!({"op": "tier_reads"}), "tier_reads")
    }

    /// The flat transient proof-cache accounting object; the caller validates it.
    pub fn tier_cache(&mut self) -> Result<Value, GoalError> {
        self.typed(json!({"op": "tier_cache"}), "tier_cache")
    }

    /// The flat second-copy protection accounting object; the caller validates it.
    pub fn tier_mirror(&mut self) -> Result<Value, GoalError> {
        self.typed(json!({"op": "tier_mirror"}), "tier_mirror")
    }

    /// The flat rotated triplicate pool accounting object; the caller validates it.
    pub fn tier_pool(&mut self) -> Result<Value, GoalError> {
        self.typed(json!({"op": "tier_pool"}), "tier_pool")
    }

    /// The flat four-group coding accounting object; the caller validates it.
    pub fn tier_code(&mut self) -> Result<Value, GoalError> {
        self.typed(json!({"op": "tier_code"}), "tier_code")
    }

    /// The flat compact-frame accounting object; the caller validates it.
    pub fn compaction(&mut self) -> Result<Value, GoalError> {
        self.typed(json!({"op": "compaction"}), "compaction")
    }

    pub fn shutdown(&mut self) -> Result<bool, GoalError> {
        self.typed(json!({"op": "shutdown"}), "shutdown")
    }

    fn typed<T: DeserializeOwned>(&mut self, request: Value, op: &str) -> Result<T, GoalError> {
        let value = self.call(request)?;
        serde_json::from_value(value)
            .map_err(|error| GoalError::Invalid(format!("{op} result is not valid: {error}")))
    }
}
