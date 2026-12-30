//! Shared names, refusals, policy and work counters for path leases.

use super::codec::{CodecError, Ordinal, get_str, get_varint, put_str, put_varint};
use super::format::FormatError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

pub const DOMAIN: &str = "qoredb-path-lease-domain/v1";
pub const RUN_SIZE: u128 = 3;
pub const MAX_LIVE_BORROWS: usize = 6;
pub const MAX_ACQUIRE_RESTARTS: u32 = 4;
pub const MAX_PENDING_UNSELECTED_FILES: usize = 12;

const TOKEN_MAGIC: &[u8; 4] = b"PLTK";
const TOKEN_VERSION: u8 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Io(ErrorKind),
    Format(FormatError),
    Codec(CodecError),
    WrongDomain,
    BadMagic,
    BadVersion,
    BadSelector,
    BadFormat,
    InvalidPath,
    Gap,
    BeyondHead,
    MissingSelectedFile(String),
    DigestMismatch,
    WrongSegment,
    WrongFormat,
    WrongCount,
    BadOrder,
    ContentMismatch,
    WrongNode,
    WrongLevel,
    WrongPrefix,
    LogicalDigestMismatch,
    StaleSelection,
    StaleToken,
    ForeignToken,
    BorrowBudgetFull,
    PendingBudgetFull,
    UnknownLease(u64),
    UnleasedEdge(String),
    Denied(String),
    NotRetained(u128),
    MissingLeasePage(String),
    Overflow,
}

impl From<FormatError> for Refusal {
    fn from(error: FormatError) -> Self {
        Self::Format(error)
    }
}

impl From<CodecError> for Refusal {
    fn from(error: CodecError) -> Self {
        Self::Codec(error)
    }
}

impl From<std::io::Error> for Refusal {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.kind())
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct LeaseWork {
    pub root_reads: u64,
    pub root_bytes_read: u64,
    pub node_reads: u64,
    pub node_bytes_read: u64,
    pub unit_reads: u64,
    pub unit_bytes_read: u64,
    pub node_writes: u64,
    pub node_bytes_written: u64,
    pub unit_writes: u64,
    pub unit_bytes_written: u64,
    pub path_steps: u64,
    pub update_reads: u64,
    pub update_writes: u64,
    pub update_path_pages_written: u64,
    pub selections: u64,
    pub failed_selections: u64,
    pub retirements: u64,
    pub retire_checks: u64,
    pub retire_deferred: u64,
    pub retire_bytes_freed: u64,
    pub acquisitions: u64,
    pub acquisition_attempts: u64,
    pub acquisition_restarts: u64,
    pub leases_issued: u64,
    pub lease_pages: u64,
    pub releases: u64,
    pub duplicate_releases: u64,
    pub abandoned_leases: u64,
    pub budget_refusals: u64,
    pub pending_budget_refusals: u64,
    pub state_saves: u64,
    pub state_bytes_written: u64,
    pub state_opens: u64,
    pub state_bytes_read: u64,
    pub logical_views: u64,
    pub logical_segments_read: u64,
    pub cursor_resumes: u64,
    pub cursor_records: u64,
    pub transaction_redeliveries: u64,
    pub transaction_members_redelivered: u64,
    pub exact_request_retries: u64,
    pub changed_intent_refusals: u64,
    pub policy_denials: u64,
    pub unleased_refusals: u64,
    pub missing_selected_refusals: u64,
    pub digest_refusals: u64,
    pub stale_selection_refusals: u64,
    pub stale_token_refusals: u64,
    pub caught_up_tokens: u64,
    pub foreign_token_refusals: u64,
    pub budget_full_observed: u64,
}

impl LeaseWork {
    pub fn add(&mut self, other: &Self) {
        self.root_reads += other.root_reads;
        self.root_bytes_read += other.root_bytes_read;
        self.node_reads += other.node_reads;
        self.node_bytes_read += other.node_bytes_read;
        self.unit_reads += other.unit_reads;
        self.unit_bytes_read += other.unit_bytes_read;
        self.node_writes += other.node_writes;
        self.node_bytes_written += other.node_bytes_written;
        self.unit_writes += other.unit_writes;
        self.unit_bytes_written += other.unit_bytes_written;
        self.path_steps += other.path_steps;
        self.update_reads += other.update_reads;
        self.update_writes += other.update_writes;
        self.update_path_pages_written += other.update_path_pages_written;
        self.selections += other.selections;
        self.failed_selections += other.failed_selections;
        self.retirements += other.retirements;
        self.retire_checks += other.retire_checks;
        self.retire_deferred += other.retire_deferred;
        self.retire_bytes_freed += other.retire_bytes_freed;
        self.acquisitions += other.acquisitions;
        self.acquisition_attempts += other.acquisition_attempts;
        self.acquisition_restarts += other.acquisition_restarts;
        self.leases_issued += other.leases_issued;
        self.lease_pages += other.lease_pages;
        self.releases += other.releases;
        self.duplicate_releases += other.duplicate_releases;
        self.abandoned_leases += other.abandoned_leases;
        self.budget_refusals += other.budget_refusals;
        self.pending_budget_refusals += other.pending_budget_refusals;
        self.state_saves += other.state_saves;
        self.state_bytes_written += other.state_bytes_written;
        self.state_opens += other.state_opens;
        self.state_bytes_read += other.state_bytes_read;
        self.logical_views += other.logical_views;
        self.logical_segments_read += other.logical_segments_read;
        self.cursor_resumes += other.cursor_resumes;
        self.cursor_records += other.cursor_records;
        self.transaction_redeliveries += other.transaction_redeliveries;
        self.transaction_members_redelivered += other.transaction_members_redelivered;
        self.exact_request_retries += other.exact_request_retries;
        self.changed_intent_refusals += other.changed_intent_refusals;
        self.policy_denials += other.policy_denials;
        self.unleased_refusals += other.unleased_refusals;
        self.missing_selected_refusals += other.missing_selected_refusals;
        self.digest_refusals += other.digest_refusals;
        self.stale_selection_refusals += other.stale_selection_refusals;
        self.stale_token_refusals += other.stale_token_refusals;
        self.caught_up_tokens += other.caught_up_tokens;
        self.foreign_token_refusals += other.foreign_token_refusals;
        self.budget_full_observed += other.budget_full_observed;
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    pub erased_seqs: BTreeSet<u128>,
    pub denied_keys: BTreeSet<String>,
}

impl Policy {
    pub fn check_record(&self, seq: Ordinal, keys: &[String]) -> Result<(), Refusal> {
        if self.erased_seqs.contains(&seq.0) {
            return Err(Refusal::NotRetained(seq.0));
        }
        for key in keys {
            if self.denied_keys.contains(key) {
                return Err(Refusal::Denied(key.clone()));
            }
        }
        Ok(())
    }
}

pub fn safe_relative(path: &str) -> Option<PathBuf> {
    if path.is_empty() {
        return None;
    }
    let parsed = Path::new(path);
    if !parsed
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
    {
        return None;
    }
    Some(parsed.to_path_buf())
}

pub fn first_seq(segment: Ordinal) -> Result<Ordinal, Refusal> {
    segment.checked_mul(RUN_SIZE).ok_or(Refusal::Overflow)
}

pub fn locate(seq: Ordinal) -> (Ordinal, u128) {
    (Ordinal(seq.0 / RUN_SIZE), seq.0 % RUN_SIZE)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub domain: String,
    pub next_seq: Ordinal,
}

impl Token {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(TOKEN_MAGIC);
        out.push(TOKEN_VERSION);
        put_str(&self.domain, &mut out);
        put_varint(self.next_seq.0, &mut out);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Refusal> {
        if bytes.len() < 5 || &bytes[..4] != TOKEN_MAGIC {
            return Err(Refusal::BadMagic);
        }
        let mut at = 4;
        if bytes[at] != TOKEN_VERSION {
            return Err(Refusal::BadVersion);
        }
        at += 1;
        let domain = get_str(bytes, &mut at)?;
        if domain.is_empty() {
            return Err(Refusal::BadSelector);
        }
        let next_seq = Ordinal(get_varint(bytes, &mut at)?);
        if at != bytes.len() {
            return Err(Refusal::BadSelector);
        }
        Ok(Self { domain, next_seq })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    pub domain: String,
    pub through: Ordinal,
}

impl Pin {
    pub fn references(&self, domain: &str, head: Ordinal) -> Result<(), Refusal> {
        if self.domain != domain {
            return Err(Refusal::ForeignToken);
        }
        if self.through > head {
            return Err(Refusal::StaleToken);
        }
        Ok(())
    }
}
