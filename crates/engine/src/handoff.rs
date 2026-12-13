//! Opt-in process-loss prototype. One trusted publisher, one fixed domain per store.

#[cfg(feature = "branches")]
pub mod branches;
pub mod owner;
mod publication;
mod relocation;
mod replay;
#[cfg(feature = "quorum")]
mod suffix;
#[cfg(test)]
mod tests;

use std::path::Path;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    CommitRequest, Cut, Mutation, Operation, RecoveryMode, Selector, Store, StoreId, StoreOptions,
};
use owner::{Call, Refusal, Response, digest};

const OPTIONS: StoreOptions = StoreOptions {
    cache_bytes: 1024 * 1024,
};
const ROOT: &str = "publication";
const MAX_REPLAY: u64 = 8;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub enum Design {
    Batch,
    Frontier,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub enum Node {
    A,
    B,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub enum Boundary {
    Prepared,
    Closed,
    Fenced,
}

/// Trusted transport to independently durable owners. `boundary` is a crash-test hook.
pub trait Transport: Sync {
    fn exchange(&self, node: Node, request: Call) -> Response;
    fn boundary(&self, _phase: Boundary, _work: &Work) {}
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub enum Fault {
    Unavailable,
    Corrupt,
    Conflict,
    Scope,
    Invalid,
    Mismatch,
    Limit,
    Reopen,
}

impl From<Refusal> for Fault {
    fn from(err: Refusal) -> Self {
        match err {
            Refusal::Stale => Self::Scope,
            Refusal::Unavailable => Self::Unavailable,
            Refusal::Corrupt => Self::Corrupt,
        }
    }
}

impl From<crate::Error> for Fault {
    fn from(error: crate::Error) -> Self {
        match error {
            crate::Error::Corrupt(_) | crate::Error::RequestConflict => Self::Corrupt,
            crate::Error::Limit(_) => Self::Limit,
            crate::Error::Invalid(_) | crate::Error::Unsupported(_) => Self::Invalid,
            _ => Self::Reopen,
        }
    }
}

type Result<T> = std::result::Result<T, Fault>;

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    pub domain: StoreId,
    pub epoch: u64,
    pub group: u64,
    pub through: u64,
    pub checkpoint: u64,
    pub commitment: String,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub key: u8,
    pub time: i64,
    pub value: Option<String>,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Guard {
    pub pin: Pin,
    pub pointer: u8,
    pub start: u8,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Intent {
    pub id: u64,
    pub guard: Option<Guard>,
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub first: u64,
    pub number: u64,
    pub items: Vec<Intent>,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub position: u64,
    pub ordinal: usize,
    pub change: Change,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Work {
    pub catalog_bytes: u64,
    pub object_bytes: u64,
    pub fetched_bytes: u64,
    pub copied_bytes: u64,
    pub puts: u64,
    pub gets: u64,
    pub closes: u64,
    pub fences: u64,
    pub decoded: u64,
    pub lookups: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
enum Phase {
    Active,
    Copying(u64),
    Backfill { high: u64, cursor: u64, stop: u64 },
    Ready,
    Fenced,
}

#[derive(Clone, Serialize, Deserialize)]
struct State {
    arm: Design,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    profile: Option<String>,
    pin: Pin,
    last_left: u64,
    phase: Phase,
}

#[derive(Serialize, Deserialize)]
struct Seal {
    domain: StoreId,
    arm: Design,
    epoch: u64,
    group: u64,
    first: u64,
    count: usize,
    previous: String,
    previous_left: u64,
    commitment: String,
    objects: [Option<String>; 2],
    ordered: Option<Vec<Ticket>>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Ticket {
    slot: usize,
    id: u64,
    guard: Option<Guard>,
    keys: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct Fragment {
    commitment: String,
    lane: usize,
    values: Vec<Change>,
    tickets: Option<Vec<Ticket>>,
}

fn lane(key: u8) -> usize {
    usize::from(key >= 128)
}

fn node(epoch: u64, lane: usize) -> Node {
    if epoch == 1 && lane == 0 {
        Node::A
    } else {
        Node::B
    }
}

fn encode<T: Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|_| Fault::Invalid)
}

fn put(key: String, time: Option<i64>, payload: String) -> Mutation {
    Mutation {
        entity: key,
        event_time: time,
        operation: Operation::Put { payload },
    }
}

fn lookup<T: DeserializeOwned>(
    store: &Store,
    cut: Cut,
    key: &str,
    selector: Selector,
) -> Result<Option<T>> {
    match store.point(cut, key, selector)? {
        None => Ok(None),
        Some(v) => match v.operation {
            Operation::Put { payload } => serde_json::from_str(&payload)
                .map(Some)
                .map_err(|_| Fault::Corrupt),
            _ => Err(Fault::Corrupt),
        },
    }
}

pub struct Publisher<T> {
    catalog: Store,
    state: State,
    transport: T,
    work: Work,
    #[cfg(feature = "quorum")]
    tail: Option<suffix::Tail>,
}

impl<T: Transport> Publisher<T> {
    pub fn create(path: &Path, arm: Design, idle: u8, transport: T) -> Result<Self> {
        if idle > 128 {
            return Err(Fault::Limit);
        }
        let catalog = Store::create_with_recovery(path, OPTIONS, RecoveryMode::AllocatorSnapshot)?;
        let domain = catalog.info()?.store_id;
        let state = State {
            arm,
            profile: None,
            pin: Pin {
                domain,
                epoch: 1,
                group: 0,
                through: 0,
                checkpoint: 0,
                commitment: digest(&domain.to_string()),
            },
            last_left: 0,
            phase: Phase::Active,
        };
        let mut this = Self {
            catalog,
            state: state.clone(),
            transport,
            work: Work::default(),
            #[cfg(feature = "quorum")]
            tail: None,
        };
        let entries = (0..idle)
            .map(|id| put(format!("idle/{id}"), None, "inactive".into()))
            .collect();
        this.persist(state, entries)?;
        Ok(this)
    }

    pub fn recover(path: &Path, transport: T) -> Result<Self> {
        Self::recover_for(path, transport, None)
    }

    fn recover_for(path: &Path, transport: T, profile: Option<&str>) -> Result<Self> {
        let catalog = Store::open_without_full_repair(path, OPTIONS)?;
        if catalog.info()?.recovery_mode != RecoveryMode::AllocatorSnapshot {
            return Err(Fault::Corrupt);
        }
        let cut = catalog.pin(None)?;
        let state: State = lookup(&catalog, cut, ROOT, Selector::Latest)?.ok_or(Fault::Corrupt)?;
        if state.profile.as_deref() != profile {
            return Err(Fault::Scope);
        }
        if state.pin.domain != cut.store_id || state.pin.checkpoint != cut.sequence {
            return Err(Fault::Corrupt);
        }
        let mut this = Self {
            catalog,
            state,
            transport,
            work: Work {
                lookups: 1,
                ..Work::default()
            },
            #[cfg(feature = "quorum")]
            tail: None,
        };
        if matches!(this.state.phase, Phase::Ready | Phase::Fenced) {
            this.activate()?;
        }
        let last = this.state.pin.group;
        if last > 0 {
            this.group(last)?;
        }
        if this.work.decoded > MAX_REPLAY {
            return Err(Fault::Limit);
        }
        Ok(this)
    }

    pub fn pin(&self) -> Pin {
        self.state.pin.clone()
    }

    pub fn catalog_info(&self) -> Result<crate::StoreInfo> {
        Ok(self.catalog.info()?)
    }

    pub fn take_work(&mut self) -> Work {
        std::mem::take(&mut self.work)
    }

    fn persist(&mut self, mut next: State, mut changes: Vec<Mutation>) -> Result<()> {
        next.pin.checkpoint = self
            .state
            .pin
            .checkpoint
            .checked_add(1)
            .ok_or(Fault::Limit)?;
        changes.push(put(ROOT.into(), None, encode(&next)?));
        let request = CommitRequest {
            request_id: format!("publish/{}", next.pin.checkpoint),
            mutations: changes,
        };
        self.work.catalog_bytes += encode(&request)?.len() as u64;
        #[cfg(feature = "quorum")]
        if let Some(tail) = &mut self.tail {
            tail.extend(&self.state, &next, request)?;
            self.work.closes += 1;
            self.state = next;
            return Ok(());
        }
        let receipt = self.catalog.commit(&request)?;
        if receipt.sequence != next.pin.checkpoint {
            return Err(Fault::Reopen);
        }
        self.work.closes += 1;
        self.state = next;
        Ok(())
    }

    fn at<U: DeserializeOwned>(
        &mut self,
        pin: &Pin,
        key: &str,
        selector: Selector,
    ) -> Result<Option<U>> {
        self.work.lookups += 1;
        let cut = Cut {
            store_id: pin.domain,
            sequence: pin.checkpoint,
        };
        #[cfg(feature = "quorum")]
        if let Some(tail) = &mut self.tail {
            return tail.at(&self.catalog, cut, key, selector);
        }
        lookup(&self.catalog, cut, key, selector)
    }

    #[cfg(feature = "branches")]
    fn version_history(
        &mut self,
        cut: Cut,
        key: &str,
        after: u64,
        limits: crate::PageLimits,
    ) -> Result<crate::Page<crate::Version, u64>> {
        self.work.lookups += 1;
        #[cfg(feature = "quorum")]
        if let Some(tail) = &mut self.tail {
            return tail.history(&self.catalog, cut, key, after, limits);
        }
        self.catalog
            .history(cut, key, after, limits)
            .map_err(Fault::from)
    }
}
