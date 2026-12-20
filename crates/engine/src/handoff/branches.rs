//! Branch-scoped text and history views over Batch publication.

mod block;
#[cfg(feature = "quorum")]
mod image;
#[cfg(feature = "quorum")]
mod prepared;
mod query;
#[cfg(feature = "quorum")]
pub(crate) use query::rank_candidates;
#[cfg(feature = "quorum")]
mod serving;
#[cfg(feature = "quorum")]
pub use serving::PublicationWork;
#[cfg(test)]
mod tests;
#[cfg(feature = "quorum")]
pub(crate) mod tx;
mod types;
mod write;

#[cfg(feature = "quorum")]
pub(crate) use image::Image;
#[cfg(feature = "quorum")]
pub(crate) use prepared::Draft;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::owner::digest;
use super::{
    Change, Design, Fault, Intent, Phase, Pin, Publisher, ROOT, State, Transport, Work, encode, put,
};
use crate::{Mutation, Receipt, Selector, StoreInfo, VersionId};
use block::{Block, Layers};
pub use types::*;

type Result<T> = std::result::Result<T, Error>;
const PROFILE: &str = "branches/v1/profile";
#[cfg(feature = "quorum")]
const REPLICATED: &str = "branches/quorum/v1";
const APPLIED: &str = "branches/v1/installed";
const ACCESS: &str = "branches/v1/policy";
const MARKER: u8 = 255;

#[derive(Default, Clone, Serialize, Deserialize)]
struct Policy {
    revision: u64,
    blocked: BTreeSet<u32>,
    denied: BTreeSet<u8>,
    erased: BTreeSet<u8>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Upper {
    checkpoint: u64,
    through: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct Anchor {
    owner: u32,
    parent: Option<View>,
    ancestors: BTreeMap<u32, Upper>,
    private_keys: BTreeSet<u8>,
    head: u64,
    projection: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Link {
    path: String,
    checkpoint: u64,
    checksum: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Tile {
    base: Link,
    delta: Option<Link>,
}

type Directory = BTreeMap<u8, Tile>;

#[derive(Clone, Serialize, Deserialize)]
enum Kind {
    Fork,
    Update,
    Policy(Rule),
    #[cfg(feature = "quorum")]
    Control,
}

#[derive(Serialize, Deserialize)]
struct Marker {
    branch: u32,
    prior: u64,
    request_hash: String,
    kind: Kind,
}

struct Event {
    marker: Marker,
    documents: Vec<Document>,
    request: u64,
}

/// The caller supplies an authenticated actor. Actor 0 administers policy.
pub struct BranchStore<T> {
    publisher: Publisher<T>,
    plan: Plan,
    policy: Policy,
    heat: BTreeMap<(u32, u8), u64>,
    work: IndexWork,
    frontier: bool,
    #[cfg(feature = "quorum")]
    pub(crate) validation_probes: u64,
}

fn directory_key(branch: u32) -> String {
    format!("directory/{branch}")
}
fn anchor_key(branch: u32) -> String {
    format!("anchor/{branch}")
}

fn version_key(branch: u32, key: u8) -> String {
    format!("version/{branch}/{key}")
}

fn parse<U: DeserializeOwned>(data: &str) -> Result<U> {
    serde_json::from_str(data).map_err(|_| Error::Gap)
}

fn root_changes(branch: u32, mut anchor: Anchor, dir: &Directory) -> Result<Vec<Mutation>> {
    let data = encode(dir)?;
    anchor.projection = digest(&data);
    Ok(vec![
        put(directory_key(branch), None, data),
        put(anchor_key(branch), None, encode(&anchor)?),
    ])
}

impl<T: Transport> BranchStore<T> {
    pub fn create(path: &Path, plan: Plan, transport: T) -> Result<Self> {
        Self::initialize(path, plan, transport, PROFILE)
    }

    #[cfg(feature = "quorum")]
    pub(crate) fn new_replica(path: &Path, transport: T) -> Result<Self> {
        Self::initialize(path, Plan::Roots, transport, REPLICATED)
    }

    fn initialize(path: &Path, plan: Plan, transport: T, profile: &str) -> Result<Self> {
        let mut publisher = Publisher::create(path, Design::Batch, 0, transport)?;
        let policy = Policy::default();
        let root = Anchor {
            owner: 0,
            parent: None,
            ancestors: BTreeMap::new(),
            private_keys: BTreeSet::new(),
            head: 0,
            projection: String::new(),
        };
        let mut entries = root_changes(0, root, &Directory::new())?;
        entries.push(put(PROFILE.into(), None, encode(&plan)?));
        entries.push(put(ACCESS.into(), None, encode(&policy)?));
        let mut state = publisher.state.clone();
        state.profile = Some(profile.into());
        publisher.persist(state, entries)?;
        Ok(Self {
            publisher,
            plan,
            policy,
            heat: BTreeMap::new(),
            work: IndexWork::default(),
            frontier: false,
            #[cfg(feature = "quorum")]
            validation_probes: 0,
        })
    }

    /// Refuse rollback below an independently known minimum policy revision.
    pub fn recover(path: &Path, transport: T, policy_floor: u64) -> Result<Self> {
        Self::open_profile(path, transport, policy_floor, PROFILE)
    }

    #[cfg(feature = "quorum")]
    pub(crate) fn open_replica(path: &Path, transport: T) -> Result<Self> {
        Self::open_profile(path, transport, 0, REPLICATED)
    }

    fn open_profile(path: &Path, transport: T, policy_floor: u64, profile: &str) -> Result<Self> {
        let mut publisher = Publisher::recover_for(path, transport, Some(profile))?;
        let pin = publisher.pin();
        if publisher.state.arm != Design::Batch || pin.through != pin.group {
            return Err(Error::Invalid);
        }
        let plan = publisher
            .at(&pin, PROFILE, Selector::Latest)?
            .ok_or(Error::Gap)?;
        let policy: Policy = publisher
            .at(&pin, ACCESS, Selector::Latest)?
            .ok_or(Error::Gap)?;
        if policy.revision < policy_floor {
            return Err(Error::Stale);
        }
        Ok(Self {
            publisher,
            plan,
            policy,
            heat: BTreeMap::new(),
            work: IndexWork::default(),
            frontier: false,
            #[cfg(feature = "quorum")]
            validation_probes: 0,
        })
    }

    pub fn take_work(&mut self) -> (Work, IndexWork) {
        (self.publisher.take_work(), std::mem::take(&mut self.work))
    }

    #[cfg(feature = "quorum")]
    pub(crate) fn use_frontier(&mut self) -> Result<()> {
        if self.plan != Plan::Roots || self.publisher.state.profile.as_deref() != Some(REPLICATED) {
            return Err(Error::Invalid);
        }
        self.frontier = true;
        Ok(())
    }

    #[cfg(feature = "quorum")]
    pub(crate) fn index_work(&self) -> IndexWork {
        self.work
    }

    pub fn catalog_info(&self) -> Result<StoreInfo> {
        Ok(self.publisher.catalog_info()?)
    }

    #[cfg(feature = "quorum")]
    pub(crate) fn applied(&self) -> (Pin, u64) {
        (self.publisher.pin(), self.policy.revision)
    }

    #[cfg(feature = "quorum")]
    pub(crate) fn installed(&mut self) -> Result<Option<String>> {
        Ok(self
            .publisher
            .at(&self.publisher.pin(), APPLIED, Selector::Latest)?)
    }

    #[cfg(feature = "quorum")]
    pub(crate) fn projection_frames(&self) -> Result<u64> {
        let mut bytes = self.catalog_info()?.stored_frame_bytes;
        for node in [super::Node::A, super::Node::B] {
            let text = self
                .publisher
                .transport
                .exchange(node, super::Call::Info)
                .map_err(Fault::from)?;
            bytes += parse::<StoreInfo>(&text)?.stored_frame_bytes;
        }
        Ok(bytes)
    }
    pub fn start_move(&mut self) -> Result<()> {
        Ok(self.publisher.start_move()?)
    }
    pub fn advance_move(&mut self) -> Result<bool> {
        Ok(self.publisher.advance_move()?)
    }

    pub fn view(&mut self, actor: u32, branch: u32, at: Option<Pin>) -> Result<View> {
        let view = View {
            branch,
            cut: at.unwrap_or_else(|| self.publisher.pin()),
            policy: self.policy.revision,
        };
        self.authorize(actor, &view)?;
        Ok(view)
    }

    fn authorize(&mut self, actor: u32, view: &View) -> Result<Anchor> {
        if self.policy.blocked.contains(&view.branch) {
            return Err(Error::Forbidden);
        }
        let now = self.publisher.pin();
        if view.cut.domain != now.domain
            || view.cut.checkpoint > now.checkpoint
            || view.policy != self.policy.revision
        {
            return Err(Error::Stale);
        }
        let state: State = self
            .publisher
            .at(&view.cut, ROOT, Selector::Latest)?
            .ok_or(Error::Gap)?;
        if state.pin != view.cut {
            return Err(Error::Stale);
        }
        let anchor = self
            .anchor(view.branch, &view.cut)?
            .ok_or(Error::Forbidden)?;
        if anchor.owner != actor {
            return Err(Error::Forbidden);
        }
        Ok(anchor)
    }

    fn anchor(&mut self, branch: u32, pin: &Pin) -> Result<Option<Anchor>> {
        Ok(self
            .publisher
            .at(pin, &anchor_key(branch), Selector::Latest)?)
    }

    fn directory(&mut self, view: &View, anchor: &Anchor) -> Result<Directory> {
        let dir: Option<Directory> = self
            .publisher
            .at(&view.cut, &directory_key(view.branch), Selector::Latest)?
            .ok_or(Error::Gap)?;
        let dir = dir.ok_or(Error::Gap)?;
        if digest(&encode(&dir)?) != anchor.projection {
            return Err(Error::Gap);
        }
        Ok(dir)
    }

    fn fetch_block(&mut self, link: &Link) -> Result<Block> {
        let mut at = self.publisher.pin();
        if link.checkpoint > at.checkpoint {
            return Err(Error::Gap);
        }
        at.checkpoint = link.checkpoint;
        let block: Block = self
            .publisher
            .at(&at, &link.path, Selector::Latest)?
            .ok_or(Error::Gap)?;
        self.work.probes += 1;
        if !block.valid_shape() || digest(&encode(&block)?) != link.checksum {
            return Err(Error::Gap);
        }
        Ok(block)
    }

    fn layers(&mut self, tile: Option<&Tile>) -> Result<Layers> {
        match tile {
            None => Ok(Layers {
                base: Block::default(),
                delta: Block::default(),
            }),
            Some(t) => Ok(Layers {
                base: self.fetch_block(&t.base)?,
                delta: t
                    .delta
                    .as_ref()
                    .map(|l| self.fetch_block(l))
                    .transpose()?
                    .unwrap_or_default(),
            }),
        }
    }

    fn event(&mut self, position: u64) -> Result<Event> {
        self.work.fetched_groups += 1;
        let group = self.publisher.group(position)?;
        if group.items.len() != 1 || group.first != position {
            return Err(Error::Gap);
        }
        let mut item = group.items.into_iter().next().ok_or(Error::Gap)?;
        let control = item
            .changes
            .pop()
            .filter(|c| c.key == MARKER)
            .ok_or(Error::Gap)?;
        let marker: Marker = parse(control.value.as_deref().ok_or(Error::Gap)?)?;
        if marker.prior >= position
            || matches!(marker.kind, Kind::Update) == item.changes.is_empty()
        {
            return Err(Error::Gap);
        }
        let documents = item
            .changes
            .into_iter()
            .enumerate()
            .map(|(i, c)| {
                let (previous, edit) = parse(c.value.as_deref().ok_or(Error::Gap)?)?;
                let id = VersionId {
                    transaction: position,
                    ordinal: i as u16,
                };
                Ok(Document {
                    key: c.key,
                    time: c.time,
                    id,
                    previous,
                    edit,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Event {
            marker,
            documents,
            request: item.id,
        })
    }
}
