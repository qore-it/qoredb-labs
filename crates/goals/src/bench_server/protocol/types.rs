//! Wire request and reply types shared by every documented operation.
use super::StoreId;
use serde::{Deserialize, Serialize};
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
