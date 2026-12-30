//! Persisted selector, lease, retirement, policy and logical cursor state.

use super::codec::{hex32, unhex32};
use super::schema::{DOMAIN, LeaseWork, Pin, Policy, Refusal, Token, safe_relative};
use super::tree::{PageKind, RootMeta};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

const STATE_FILE: &str = "lease/state.json";
const STATE_TMP: &str = "lease/state.tmp";
const STATE_SCHEMA: &str = "qoredb-path-lease/state/v1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeasedPage {
    pub digest: [u8; 32],
    pub bytes: u64,
    pub kind: PageKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaseRecord {
    pub revision: u64,
    pub target_segment: u128,
    pub pages: BTreeMap<String, LeasedPage>,
    pub abandoned: bool,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetireEntry {
    pub digest: [u8; 32],
    pub bytes: u64,
    pub kind: PageKind,
    pub superseded_revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaseState {
    pub root: RootMeta,
    pub retired: BTreeMap<String, RetireEntry>,
    pub leases: BTreeMap<u64, LeaseRecord>,
    pub next_lease: u64,
    pub unselected: BTreeSet<String>,
    pub policy: Policy,
    pub pins: Vec<Pin>,
    pub cursor: Token,
}

impl LeaseState {
    pub fn leases_len(&self) -> usize {
        self.leases.len()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PageFile {
    path: String,
    digest: String,
    bytes: u64,
    kind: PageKind,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct RetireFile {
    path: String,
    digest: String,
    bytes: u64,
    kind: PageKind,
    superseded_revision: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct LeaseFile {
    id: u64,
    revision: u64,
    target_segment: String,
    abandoned: bool,
    label: String,
    pages: Vec<PageFile>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PinFile {
    domain: String,
    through: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StateFile {
    schema: String,
    domain: String,
    revision: u64,
    height: u8,
    segments: u64,
    records: u64,
    root_path: String,
    root_digest: String,
    root_bytes: u64,
    retired: Vec<RetireFile>,
    leases: Vec<LeaseFile>,
    next_lease: u64,
    unselected: Vec<String>,
    erased_seqs: Vec<String>,
    denied_keys: Vec<String>,
    pins: Vec<PinFile>,
    cursor_domain: String,
    cursor_next: String,
}

fn parse_u128(text: &str) -> Result<u128, Refusal> {
    text.parse::<u128>().map_err(|_| Refusal::BadSelector)
}

fn parse_digest(text: &str) -> Result<[u8; 32], Refusal> {
    unhex32(text).ok_or(Refusal::DigestMismatch)
}

impl StateFile {
    fn from_state(state: &LeaseState) -> Self {
        let retired = state
            .retired
            .iter()
            .map(|(path, entry)| RetireFile {
                path: path.clone(),
                digest: hex32(&entry.digest),
                bytes: entry.bytes,
                kind: entry.kind,
                superseded_revision: entry.superseded_revision,
            })
            .collect();
        let leases = state
            .leases
            .iter()
            .map(|(id, lease)| LeaseFile {
                id: *id,
                revision: lease.revision,
                target_segment: lease.target_segment.to_string(),
                abandoned: lease.abandoned,
                label: lease.label.clone(),
                pages: lease
                    .pages
                    .iter()
                    .map(|(path, page)| PageFile {
                        path: path.clone(),
                        digest: hex32(&page.digest),
                        bytes: page.bytes,
                        kind: page.kind,
                    })
                    .collect(),
            })
            .collect();
        Self {
            schema: STATE_SCHEMA.to_owned(),
            domain: state.root.domain.clone(),
            revision: state.root.revision,
            height: state.root.height,
            segments: state.root.segments,
            records: state.root.records,
            root_path: state.root.root_path.clone(),
            root_digest: hex32(&state.root.root_digest),
            root_bytes: state.root.root_bytes,
            retired,
            leases,
            next_lease: state.next_lease,
            unselected: state.unselected.iter().cloned().collect(),
            erased_seqs: state
                .policy
                .erased_seqs
                .iter()
                .map(|seq| seq.to_string())
                .collect(),
            denied_keys: state.policy.denied_keys.iter().cloned().collect(),
            pins: state
                .pins
                .iter()
                .map(|pin| PinFile {
                    domain: pin.domain.clone(),
                    through: pin.through.0.to_string(),
                })
                .collect(),
            cursor_domain: state.cursor.domain.clone(),
            cursor_next: state.cursor.next_seq.0.to_string(),
        }
    }

    fn into_state(self) -> Result<LeaseState, Refusal> {
        if self.schema != STATE_SCHEMA {
            return Err(Refusal::BadVersion);
        }
        if self.domain != DOMAIN {
            return Err(Refusal::WrongDomain);
        }
        let root = RootMeta {
            revision: self.revision,
            domain: self.domain,
            height: self.height,
            segments: self.segments,
            records: self.records,
            root_path: self.root_path,
            root_digest: parse_digest(&self.root_digest)?,
            root_bytes: self.root_bytes,
        };
        root.validate(DOMAIN)?;
        let mut retired = BTreeMap::new();
        for entry in self.retired {
            if safe_relative(&entry.path).is_none() {
                return Err(Refusal::InvalidPath);
            }
            if retired
                .insert(
                    entry.path.clone(),
                    RetireEntry {
                        digest: parse_digest(&entry.digest)?,
                        bytes: entry.bytes,
                        kind: entry.kind,
                        superseded_revision: entry.superseded_revision,
                    },
                )
                .is_some()
            {
                return Err(Refusal::BadSelector);
            }
        }
        let mut leases = BTreeMap::new();
        for lease in self.leases {
            if lease.id == 0 || lease.id >= self.next_lease {
                return Err(Refusal::BadSelector);
            }
            let target_segment = parse_u128(&lease.target_segment)?;
            let mut pages = BTreeMap::new();
            for page in lease.pages {
                if safe_relative(&page.path).is_none() {
                    return Err(Refusal::InvalidPath);
                }
                if pages
                    .insert(
                        page.path.clone(),
                        LeasedPage {
                            digest: parse_digest(&page.digest)?,
                            bytes: page.bytes,
                            kind: page.kind,
                        },
                    )
                    .is_some()
                {
                    return Err(Refusal::BadSelector);
                }
            }
            if leases
                .insert(
                    lease.id,
                    LeaseRecord {
                        revision: lease.revision,
                        target_segment,
                        pages,
                        abandoned: lease.abandoned,
                        label: lease.label,
                    },
                )
                .is_some()
            {
                return Err(Refusal::BadSelector);
            }
        }
        let mut unselected = BTreeSet::new();
        for path in self.unselected {
            if safe_relative(&path).is_none() || !unselected.insert(path) {
                return Err(Refusal::InvalidPath);
            }
        }
        let mut erased_seqs = BTreeSet::new();
        for seq in self.erased_seqs {
            if !erased_seqs.insert(parse_u128(&seq)?) {
                return Err(Refusal::BadSelector);
            }
        }
        let denied_keys: BTreeSet<String> = self.denied_keys.into_iter().collect();
        let mut pins = Vec::new();
        for pin in self.pins {
            pins.push(Pin {
                domain: pin.domain,
                through: super::codec::Ordinal(parse_u128(&pin.through)?),
            });
        }
        let cursor = Token {
            domain: self.cursor_domain,
            next_seq: super::codec::Ordinal(parse_u128(&self.cursor_next)?),
        };
        Ok(LeaseState {
            root,
            retired,
            leases,
            next_lease: self.next_lease,
            unselected,
            policy: Policy {
                erased_seqs,
                denied_keys,
            },
            pins,
            cursor,
        })
    }
}

pub fn encode_state(state: &LeaseState) -> Result<Vec<u8>, Refusal> {
    let file = StateFile::from_state(state);
    serde_json::to_vec(&file).map_err(|_| Refusal::BadSelector)
}

pub fn decode_state(bytes: &[u8]) -> Result<LeaseState, Refusal> {
    let file: StateFile = serde_json::from_slice(bytes).map_err(|_| Refusal::BadSelector)?;
    file.into_state()
}

pub fn save_state(root: &Path, state: &LeaseState, work: &mut LeaseWork) -> Result<(), Refusal> {
    let bytes = encode_state(state)?;
    let tmp = root.join(STATE_TMP);
    let target = root.join(STATE_FILE);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&tmp, &bytes)?;
    fs::File::open(&tmp)?.sync_all()?;
    fs::rename(&tmp, &target)?;
    fs::File::open(target.parent().ok_or(Refusal::InvalidPath)?)?.sync_all()?;
    work.state_saves += 1;
    work.state_bytes_written += bytes.len() as u64;
    Ok(())
}

pub fn load_state(
    root: &Path,
    work: &mut LeaseWork,
    expected_domain: &str,
) -> Result<LeaseState, Refusal> {
    if expected_domain != DOMAIN {
        return Err(Refusal::WrongDomain);
    }
    let bytes = fs::read(root.join(STATE_FILE)).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            Refusal::MissingSelectedFile(STATE_FILE.to_owned())
        } else {
            Refusal::from(error)
        }
    })?;
    work.state_opens += 1;
    work.state_bytes_read += bytes.len() as u64;
    decode_state(&bytes)
}
