//! The service wire protocol: persistent Unix stream, one 4-byte big-endian
//! length followed by UTF-8 JSON per request and reply. No initial hello.

use std::time::Duration;

use qoredb_goals::GoalError;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
mod ready;
mod wire;
pub(crate) use ready::*;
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
/// Bounds for the automatic coded-scrub interval.
pub(crate) const MIN_SCRUB_MS: u64 = 1;
pub(crate) const MAX_SCRUB_MS: u64 = 60_000;
/// Bounds for the opt-in grouped extent width and the batched scrub.
pub(crate) const MIN_EXTENT_RANGES: usize = 2;
pub(crate) const MAX_EXTENT_RANGES: usize = 256;
pub(crate) const MAX_SCRUB_BATCH: usize = 256;
pub(crate) const MAX_SCRUB_LANES: usize = 8;
/// The previous compact behaviour: no sealed-frame packing is requested.
pub(crate) const FRAME_PACKING_OFF: &str = "off";
/// Every sealed frame gets its own Zstandard-compressed compact body.
pub(crate) const FRAME_PACKING_INDEPENDENT: &str = "independent";
/// One earlier version of the same entity may be used as a dictionary.
pub(crate) const FRAME_PACKING_TEMPORAL: &str = "temporal";
/// Size-only one-hop choice using the maximum independent-versus-reference gain.
pub(crate) const FRAME_PACKING_PLANNED: &str = "planned";
/// One-hop choice weighted by the most recent 4096 successful main point hits.
pub(crate) const FRAME_PACKING_ADAPTIVE: &str = "adaptive";
/// The existing coded control: roles rotate and slots follow the whole digest.
pub(crate) const CODE_PLACEMENT_DIGEST: &str = "digest";
/// The fixed eight-row cycle: the range ordinal's three bits and their parity.
pub(crate) const CODE_PLACEMENT_CYCLE: &str = "cycle";
/// Online list scheduling by accumulated half-shard bytes.
pub(crate) const CODE_PLACEMENT_BALANCED: &str = "balanced";
/// All sixteen group masks chosen from the link loads visible at transfer.
pub(crate) const CODE_PLACEMENT_ONLINE: &str = "online";
/// The first choice of a rolling nine already sealed ranges, frozen at seal.
pub(crate) const CODE_PLACEMENT_WINDOW: &str = "window";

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
    /// The sealed-frame packing policy; an older line omits it, and the
    /// disabled policy is the only one an absent request may see.
    #[serde(default)]
    pub frame_packing: Option<String>,
    /// True only when one verified proof record may serve both dependent
    /// frames of one lookup. A current operator always echoes the bool; an
    /// older line omits it, which can only confirm the unshared path.
    #[serde(default)]
    pub share_proofs: Option<bool>,
    /// The coded placement policy. Present only on a coded binding: an
    /// explicit request is echoed exactly and an omitted flag inherits the
    /// durable stored policy. An older line omits it.
    #[serde(default)]
    pub code_placement: Option<String>,
    /// The requested automatic coded-scrub interval. Present only when the
    /// scrub is enabled; an unrequested or older line omits it.
    #[serde(default)]
    pub code_scrub_ms: Option<u64>,
    /// The grouped extent width this binding carries. Present only on a coded
    /// binding that groups there or inherited a durable width; an older line
    /// omits it and a legacy coded binding never groups.
    #[serde(default)]
    pub code_extent_ranges: Option<usize>,
    /// Physical units one scrub wakeup may process. Reported with the lane
    /// count only when the scrub runs and either differs from one.
    #[serde(default)]
    pub code_scrub_batch: Option<usize>,
    /// Parallel lanes inside one scrub wakeup; always paired with the batch.
    #[serde(default)]
    pub code_scrub_lanes: Option<usize>,
    /// Present only for copy-on-write repair.
    #[serde(default)]
    pub reflink_repair: Option<bool>,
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

mod types;
pub use types::*;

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

    /// The flat shared-proof lookup accounting object; the caller validates it.
    pub fn tier_proofs(&mut self) -> Result<Value, GoalError> {
        self.typed(json!({"op": "tier_proofs"}), "tier_proofs")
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

    /// The flat coded placement accounting object; the caller validates it.
    pub fn code_placement(&mut self) -> Result<Value, GoalError> {
        self.typed(json!({"op": "code_placement"}), "code_placement")
    }

    /// The flat code-window accounting object; the caller validates it.
    pub fn code_window(&mut self) -> Result<Value, GoalError> {
        self.typed(json!({"op": "code_window"}), "code_window")
    }

    /// The flat automatic coded-scrub status; the caller validates it.
    pub fn code_scrub(&mut self) -> Result<Value, GoalError> {
        self.typed(json!({"op": "code_scrub"}), "code_scrub")
    }

    /// The flat grouped-extent layout; the caller validates its twelve fields.
    pub fn code_extents(&mut self) -> Result<Value, GoalError> {
        self.typed(json!({"op": "code_extents"}), "code_extents")
    }

    /// The flat scrub worker billing; the caller validates its fourteen fields.
    pub fn code_workers(&mut self) -> Result<Value, GoalError> {
        self.typed(json!({"op": "code_workers"}), "code_workers")
    }

    /// Admit the explicit return of one held coded group. The caller resolves
    /// a refusal from the reply error or a `false` answer.
    pub fn code_scrub_return(&mut self, group: u8) -> Result<bool, GoalError> {
        self.typed(
            json!({"op": "code_scrub_return", "group": group}),
            "code_scrub_return",
        )
    }

    /// The flat compact-frame accounting object; the caller validates it.
    pub fn compaction(&mut self) -> Result<Value, GoalError> {
        self.typed(json!({"op": "compaction"}), "compaction")
    }

    /// The flat sealed-frame packing accounting object; the caller validates it.
    pub fn packing(&mut self) -> Result<Value, GoalError> {
        self.typed(json!({"op": "packing"}), "packing")
    }

    /// The flat one-hop packing-plan object; the caller validates it.
    pub fn packing_plan(&mut self) -> Result<Value, GoalError> {
        self.typed(json!({"op": "packing_plan"}), "packing_plan")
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
