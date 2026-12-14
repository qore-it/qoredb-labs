//! The trusted external seal of one sealed package.

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use qoredb::StoreId;
use qoredb::quorum::{Config, Head};

pub const SEAL_SCHEMA: &str = "qoredb-reference/backup-seal/v1";

/// Exact description of one package, held by the caller outside the package.
#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seal {
    pub schema: String,
    pub config: Config,
    /// The common head of the voting members at capture time.
    pub head: Head,
    /// Lowercase SHA-256 of every other field of this seal.
    pub sha256: String,
    /// Sum of the copied formatted byte streams of all stores.
    pub bytes: u64,
    /// Number of store packages; `members.len() * STORES.len()`.
    pub stores: usize,
    pub members: Vec<MemberSeal>,
    /// Sum of the audited costs of every store package.
    pub costs: Costs,
}

/// One physical member: its identity, membership and store packages.
#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberSeal {
    pub name: String,
    /// The member id stored in this member's own ledger.
    pub member: u8,
    pub voter: bool,
    pub term: u64,
    /// This member's own head; only voting members share `Seal::head`.
    pub head: Head,
    pub stores: Vec<StoreSeal>,
}

/// One store package and its audited contents.
#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreSeal {
    /// The store path under the member, e.g. `data/a`.
    pub name: String,
    pub store: StoreId,
    /// Digest of the copied formatted byte stream, as `qoredb::backup` verified it.
    pub sha256: String,
    pub bytes: u64,
    /// The store's own committed frame bytes at capture time.
    pub frames: u64,
    pub audit: Costs,
}

/// Counts produced by a full read-only `Store::audit_page` walk.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Costs {
    pub transactions: u64,
    pub events: u64,
    pub logical_payload_bytes: u64,
    pub decoded_bytes: u64,
}

impl Costs {
    pub(super) fn merge(&mut self, other: Self) {
        self.transactions += other.transactions;
        self.events += other.events;
        self.logical_payload_bytes += other.logical_payload_bytes;
        self.decoded_bytes += other.decoded_bytes;
    }
}

/// Canonical digest of everything in the seal except `sha256`.
pub(super) fn digest(seal: &Seal) -> crate::Result<String> {
    use std::fmt::Write as _;
    let mut text = String::new();
    let _ = writeln!(text, "{SEAL_SCHEMA}");
    let _ = writeln!(text, "config {}", json(&seal.config)?);
    let _ = writeln!(text, "head {}", json(&seal.head)?);
    let _ = writeln!(text, "bytes {}", seal.bytes);
    let _ = writeln!(text, "stores {}", seal.stores);
    let _ = writeln!(
        text,
        "costs {} {} {} {}",
        seal.costs.transactions,
        seal.costs.events,
        seal.costs.logical_payload_bytes,
        seal.costs.decoded_bytes
    );
    for member in &seal.members {
        let _ = writeln!(
            text,
            "member {} {} {} {} {} {}",
            member.name,
            member.member,
            member.voter,
            member.term,
            json(&member.head)?,
            member.stores.len()
        );
        for store in &member.stores {
            let _ = writeln!(
                text,
                "store {}/{} {} {} {} {} {} {} {} {}",
                member.name,
                store.name,
                store.store,
                store.frames,
                store.bytes,
                store.sha256,
                store.audit.transactions,
                store.audit.events,
                store.audit.logical_payload_bytes,
                store.audit.decoded_bytes
            );
        }
    }
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    Ok(hex(&hasher.finalize()))
}

fn json<T: serde::Serialize>(value: &T) -> crate::Result<String> {
    serde_json::to_string(value).map_err(|error| format!("seal encoding failed: {error}"))
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(char::from_digit(u32::from(byte >> 4), 16).expect("nibble"));
        text.push(char::from_digit(u32::from(byte & 0x0f), 16).expect("nibble"));
    }
    text
}
