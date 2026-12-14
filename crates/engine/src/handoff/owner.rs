//! Immutable fragments and the storage-side epoch fence.

use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    CommitRequest, Error, Mutation, Operation, RecoveryMode, Selector, Store, StoreOptions,
};

/// Reserved entity holding the owner's durable participation epoch.
pub const EPOCH_ENTITY: &str = "handoff/epoch/v1";

/// A Put carries at most this many distinct nonempty objects.
pub const MAX_PUT_OBJECTS: usize = 2;

const CACHE_BYTES: usize = 64 * 1024 * 1024;
const DIGEST_HEX_BYTES: usize = 64;

/// One request to an owner. Fenced writes carry the epoch they trust.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Call {
    Info,
    /// Stage immutable objects; each object is stored under its own digest.
    Put {
        epoch: u64,
        objects: Vec<String>,
    },
    /// Read one durable object by digest, verifying its content hash.
    Get {
        key: String,
    },
    /// Raise the durable epoch. Equal epochs are an idempotent no-op.
    Fence {
        epoch: u64,
    },
}

/// Why an owner refused to serve a call. Never a silent success.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// The call carried an epoch older than the durable epoch.
    Stale,
    /// The owner's store cannot serve, or the object is absent.
    Unavailable,
    /// Stored or supplied content contradicts its digest.
    Corrupt,
}

/// A successful call returns its value; Put and Fence return an empty string.
pub type Response = std::result::Result<String, Refusal>;

/// Lowercase 64-digit SHA256 hex of the UTF-8 bytes of `text`.
pub fn digest(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    let mut hex = String::with_capacity(DIGEST_HEX_BYTES);
    for byte in hasher.finalize() {
        hex.push(char::from_digit(u32::from(byte >> 4), 16).expect("nibble"));
        hex.push(char::from_digit(u32::from(byte & 0x0f), 16).expect("nibble"));
    }
    hex
}

fn is_digest(key: &str) -> bool {
    key.len() == DIGEST_HEX_BYTES
        && key
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// One store, one exclusive serving process.
pub struct Owner {
    store: Store,
}

impl Owner {
    pub fn create(root: &Path) -> Result<Self, Refusal> {
        let store = Store::create_with_recovery(root, options(), RecoveryMode::AllocatorSnapshot)
            .map_err(store_refusal)?;
        let mut owner = Self { store };
        owner.initialize_epoch()?;
        Ok(owner)
    }

    pub fn open(root: &Path) -> Result<Self, Refusal> {
        let store = Store::open_without_full_repair(root, options()).map_err(store_refusal)?;
        if store.info().map_err(store_refusal)?.recovery_mode != RecoveryMode::AllocatorSnapshot {
            return Err(Refusal::Corrupt);
        }
        let owner = Self { store };
        owner.durable_epoch()?;
        Ok(owner)
    }

    /// Serves one call. The process must call this from one thread only.
    pub fn handle(&mut self, call: Call) -> Response {
        match call {
            Call::Info => serde_json::to_string(&self.store.info().map_err(store_refusal)?)
                .map_err(|_| Refusal::Corrupt),
            Call::Put { epoch, objects } => self.put(epoch, objects),
            Call::Get { key } => self.get(&key),
            Call::Fence { epoch } => self.fence(epoch),
        }
    }

    fn initialize_epoch(&mut self) -> std::result::Result<(), Refusal> {
        let request = self.epoch_request(1);
        self.store.commit(&request).map_err(store_refusal)?;
        Ok(())
    }

    fn epoch_request(&self, epoch: u64) -> CommitRequest {
        CommitRequest {
            request_id: format!("handoff/epoch/v1/{epoch}"),
            mutations: vec![Mutation {
                entity: EPOCH_ENTITY.to_owned(),
                event_time: None,
                operation: Operation::Put {
                    payload: epoch.to_string(),
                },
            }],
        }
    }

    fn durable_epoch(&self) -> std::result::Result<u64, Refusal> {
        let stored = self.lookup(EPOCH_ENTITY)?;
        let Some(payload) = stored else {
            return Err(Refusal::Corrupt);
        };
        payload
            .parse::<u64>()
            .ok()
            .filter(|epoch| *epoch >= 1)
            .ok_or(Refusal::Corrupt)
    }

    fn put(&mut self, epoch: u64, objects: Vec<String>) -> Response {
        if objects.len() > MAX_PUT_OBJECTS || objects.iter().any(String::is_empty) {
            return Err(Refusal::Corrupt);
        }
        self.store_objects(epoch, objects).map(|_| String::new())
    }

    #[cfg(feature = "quorum")]
    pub(crate) fn put_run(&mut self, objects: &[String]) -> std::result::Result<bool, Refusal> {
        if objects.len() > 8 || objects.iter().any(String::is_empty) {
            return Err(Refusal::Corrupt);
        }
        self.store_objects(1, objects.to_vec())
    }

    #[cfg(feature = "quorum")]
    pub(crate) fn put_indexed(
        &mut self,
        objects: &[String],
        index: &str,
    ) -> std::result::Result<bool, Refusal> {
        if objects.len() > 8 || index.is_empty() || objects.iter().any(String::is_empty) {
            return Err(Refusal::Corrupt);
        }
        let mut values = objects.to_vec();
        values.push(index.into());
        self.store_objects(1, values)
    }

    fn store_objects(
        &mut self,
        epoch: u64,
        objects: Vec<String>,
    ) -> std::result::Result<bool, Refusal> {
        if epoch != self.durable_epoch()? {
            return Err(Refusal::Stale);
        }
        let mut pending: Vec<(String, String)> = Vec::with_capacity(objects.len());
        for object in objects {
            let key = digest(&object);
            match self.lookup(&key)? {
                Some(stored) => {
                    if stored != object || digest(&stored) != key {
                        return Err(Refusal::Corrupt);
                    }
                }
                None => match pending.iter().find(|(planned, _)| *planned == key) {
                    Some((_, planned)) if *planned != object => return Err(Refusal::Corrupt),
                    Some(_) => {}
                    None => pending.push((key, object)),
                },
            }
        }
        if pending.is_empty() {
            return Ok(false);
        }
        pending.sort_by(|left, right| left.0.cmp(&right.0));
        let mut request_id = format!("handoff/put/v1/{epoch}/");
        for (slot, (key, _)) in pending.iter().enumerate() {
            if slot > 0 {
                request_id.push('+');
            }
            request_id.push_str(key);
        }
        if pending.len() > MAX_PUT_OBJECTS {
            request_id = format!("handoff/run/v1/{epoch}/{}", digest(&request_id));
        }
        let request = CommitRequest {
            request_id,
            mutations: pending
                .into_iter()
                .map(|(key, object)| Mutation {
                    entity: key,
                    event_time: None,
                    operation: Operation::Put { payload: object },
                })
                .collect(),
        };
        self.store.commit(&request).map_err(store_refusal)?;
        Ok(true)
    }

    fn get(&self, key: &str) -> Response {
        if !is_digest(key) {
            return Err(Refusal::Corrupt);
        }
        let stored = self.lookup(key)?.ok_or(Refusal::Unavailable)?;
        if digest(&stored) != key {
            return Err(Refusal::Corrupt);
        }
        Ok(stored)
    }

    fn fence(&mut self, epoch: u64) -> Response {
        let current = self.durable_epoch()?;
        if epoch < current {
            return Err(Refusal::Stale);
        }
        if epoch == current {
            return Ok(String::new());
        }
        let request = self.epoch_request(epoch);
        self.store.commit(&request).map_err(store_refusal)?;
        Ok(String::new())
    }

    /// Latest durable payload for one entity at the current cut.
    fn lookup(&self, entity: &str) -> std::result::Result<Option<String>, Refusal> {
        let cut = self.store.pin(None).map_err(store_refusal)?;
        let version = self
            .store
            .point(cut, entity, Selector::Latest)
            .map_err(store_refusal)?;
        match version {
            None => Ok(None),
            Some(version) => version
                .operation
                .payload()
                .map(str::to_owned)
                .map(Some)
                .ok_or(Refusal::Corrupt),
        }
    }
}

fn options() -> StoreOptions {
    StoreOptions {
        cache_bytes: CACHE_BYTES,
    }
}

fn store_refusal(error: Error) -> Refusal {
    match error {
        Error::Io(_)
        | Error::Storage(_)
        | Error::OutcomeUnknown(_)
        | Error::NeedsRecovery
        | Error::FullRepairRequired => Refusal::Unavailable,
        Error::Corrupt(_)
        | Error::Invalid(_)
        | Error::Limit(_)
        | Error::Unsupported(_)
        | Error::RequestConflict => Refusal::Corrupt,
    }
}

#[cfg(test)]
mod tests;
