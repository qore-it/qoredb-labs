use super::*;
use crate::canonical::digest_of;

#[derive(Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Audit {
    schema: String,
    version: String,
    binary_sha256: String,
    scope: String,
    store_id: [u8; 16],
    head: u64,
    events: u64,
    logical_payload_bytes: u64,
    stored_frame_bytes: u64,
    audit_pages: u64,
    feed_pages: u64,
    decoded_bytes: u64,
    feed_sha256: String,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Store {
    store_id: [u8; 16],
    head: u64,
    events: u64,
    logical_payload_bytes: u64,
    stored_frame_bytes: u64,
    recovery_mode: String,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Backup {
    store: Store,
    physical_bytes: u64,
    sha256: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Drill {
    pub binary_sha256: String,
    pub drill_sha256: String,
    pub head: u64,
    pub events: u64,
    pub logical_payload_bytes: u64,
    pub physical_bytes: u64,
    pub feed_sha256: String,
    pub package_sha256: String,
    pub minimum_peak_bytes: u64,
}

impl Drill {
    pub const FILES: [&'static str; 5] = [
        "source-audit.json",
        "backup.json",
        "verify.json",
        "restore.json",
        "restored-audit.json",
    ];

    pub fn check(files: [&[u8]; 5]) -> Result<Self> {
        let source: Audit = serde_json::from_slice(files[0])?;
        let restored: Audit = serde_json::from_slice(files[4])?;
        require(
            source == restored
                && source.schema == "qoredb/release-audit/v1"
                && source.version == env!("CARGO_PKG_VERSION")
                && source.scope == "main"
                && is_sha256(&source.feed_sha256)
                && is_sha256(&source.binary_sha256),
            "source and restored main-history audits must match",
        )?;
        require(
            source.head > 0
                && source.events >= source.head
                && source.logical_payload_bytes > 0
                && source.stored_frame_bytes > 0
                && source.audit_pages == source.feed_pages
                && u128::from(source.logical_payload_bytes)
                    <= u128::from(source.audit_pages) * 8_388_608
                && source.decoded_bytes >= source.logical_payload_bytes
                && u128::from(source.logical_payload_bytes)
                    <= u128::from(source.events) * 1_048_576
                && u128::from(source.logical_payload_bytes) <= u128::from(source.head) * 4_194_304
                && u128::from(source.events) <= u128::from(source.head) * 256
                && [source.audit_pages, source.feed_pages]
                    .into_iter()
                    .all(|pages| (source.head.div_ceil(64)..=source.head).contains(&pages)),
            "empty or inconsistent main-history audit",
        )?;
        let backup: Backup = serde_json::from_slice(files[1])?;
        for raw in &files[2..4] {
            let copy: Backup = serde_json::from_slice(raw)?;
            require(backup == copy, "backup, verification and restore disagree")?;
        }
        let store = backup.store;
        require(
            backup.physical_bytes > 0
                && is_sha256(&backup.sha256)
                && matches!(store.recovery_mode.as_str(), "scan" | "allocator_snapshot")
                && store.store_id == source.store_id
                && store.head == source.head
                && store.events == source.events
                && store.logical_payload_bytes == source.logical_payload_bytes
                && store.stored_frame_bytes == source.stored_frame_bytes,
            "backup does not match the audited store",
        )?;
        let minimum_peak_bytes = backup
            .physical_bytes
            .checked_mul(3)
            .ok_or_else(|| GoalError::Invalid("store + package + restore overflow".into()))?;
        let digests = Self::FILES
            .into_iter()
            .zip(files.map(sha256_hex))
            .collect::<Vec<_>>();
        Ok(Self {
            binary_sha256: source.binary_sha256,
            drill_sha256: digest_of(&digests)?,
            head: store.head,
            events: store.events,
            logical_payload_bytes: store.logical_payload_bytes,
            physical_bytes: backup.physical_bytes,
            feed_sha256: source.feed_sha256,
            package_sha256: backup.sha256,
            minimum_peak_bytes,
        })
    }
}
