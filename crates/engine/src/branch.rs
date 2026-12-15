//! Named copy-on-write overlays on the ordinary store. Numeric positions
//! are scoped to a lineage; an inherited version keeps its original owner.
mod catalog;
#[cfg(test)]
mod crash;
mod read;
pub(crate) mod temporal;
mod write;

use crate::{SearchPath, SearchScore, StoreId, TransactionOutcome, Version};
pub(crate) use catalog::{Snapshot, check_registry};
use serde::{Deserialize, Serialize};

const MAIN: &str = "main";
const MAX_DEPTH: u8 = 16;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchCut {
    pub store_id: StoreId,
    pub branch: String,
    pub branch_id: StoreId,
    pub sequence: u64,
}

impl From<crate::Cut> for BranchCut {
    fn from(cut: crate::Cut) -> Self {
        Self {
            store_id: cut.store_id,
            branch: MAIN.into(),
            branch_id: cut.store_id,
            sequence: cut.sequence,
        }
    }
}

/// Lexicographic order. Main writes are (sequence, 0); branch operations
/// follow the main position they observed, before the next main write.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchOrder {
    pub main: u64,
    pub serial: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchInfo {
    pub name: String,
    pub store_id: StoreId,
    pub branch_id: StoreId,
    pub parent: BranchCut,
    pub created: BranchOrder,
    pub depth: u8,
    pub head: u64,
    pub own_events: u64,
    pub own_payload_bytes: u64,
    pub own_frame_bytes: u64,
}

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BranchList {
    pub inventory: BranchInventory,
    pub items: Vec<BranchInfo>,
    pub next: Option<String>,
}

/// Store-wide, not just this page. Inherited versions count exactly once.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub struct BranchInventory {
    pub store_id: StoreId,
    pub main_head: u64,
    pub named_branches: u64,
    pub branch_transactions: u64,
    pub branch_decisions: u64,
    pub events: u64,
    pub logical_payload_bytes: u64,
    pub stored_frame_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BranchVersion {
    pub origin: String,
    pub origin_id: StoreId,
    pub predecessor_origin: Option<String>,
    pub prior_live_origin: Option<String>,
    #[serde(flatten)]
    pub version: Version,
}

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BranchTransaction {
    pub store_id: StoreId,
    pub origin: String,
    pub origin_id: StoreId,
    pub order: BranchOrder,
    pub sequence: u64,
    pub request_id: String,
    pub events: Vec<BranchVersion>,
}

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BranchPage<T, C> {
    pub cut: BranchCut,
    pub items: Vec<T>,
    pub next: Option<C>,
    pub examined: usize,
    pub decoded_bytes: usize,
}

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BranchAudit {
    pub cut: BranchCut,
    pub after: u64,
    pub transactions: usize,
    pub events: usize,
    pub logical_payload_bytes: u64,
    pub next: Option<u64>,
    pub decoded_bytes: usize,
}

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BranchSearchHit {
    pub version: BranchVersion,
    pub score: SearchScore,
}

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BranchSearchPage {
    pub cut: BranchCut,
    pub branch: String,
    pub selector: String,
    pub terms: Vec<String>,
    pub path: SearchPath,
    pub documents: u64,
    pub tokens: u64,
    pub total_hits: usize,
    pub items: Vec<BranchSearchHit>,
    pub next: Option<String>,
    pub examined: usize,
    pub decoded_bytes: usize,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct BranchOutcome {
    pub branch: String,
    pub branch_id: StoreId,
    pub order: BranchOrder,
    #[serde(flatten)]
    pub outcome: TransactionOutcome,
}
