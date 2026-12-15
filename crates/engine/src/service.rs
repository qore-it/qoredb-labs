//! Persistent, same-user connections to one ordinary QoreDB store.
mod client;
mod dispatch;
mod maintenance;
mod protocol;
mod publication;
mod server;
mod transport;

pub use crate::TierCacheStatus;
pub use client::{Client, ClientError, ClientResult, Interactive};
pub use maintenance::{
    MaintenanceMode, MaintenanceOptions, MaintenanceStatus, PartitionOptions, PartitionStatus,
    TierOptions, TierReadStatus, TierStatus,
};
pub use protocol::{Fault, MAX_REQUEST, MAX_RESPONSE, PreparedTransaction, Request, VERSION};
pub use publication::CommitStats;
pub use server::{Server, ServerOptions};
