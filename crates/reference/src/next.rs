//! Keel, an opt-in single-owner event engine with its own disk format.
//!
//! A publication selects the placement, retry and version trees together.
//! Logical pins and consumers never hold an obsolete physical path. This
//! module shares the ordinary request types, not its store or authority.
//!
//! ```rust
//! use qoredb::{Condition, Mutation, Operation, TransactionRequest};
//! use qoredb_reference::next::{Encoding, Engine, Placement};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let workspace = tempfile::tempdir()?;
//! let path = workspace.path().join("orders");
//! let mut db = Engine::create(&path)?;
//! let base = db.pin("main", None)?;
//! let order = TransactionRequest {
//!     request_id: "checkout/1".into(),
//!     conditions: vec![Condition::Absent { entity: "order/1".into() }],
//!     mutations: vec![Mutation {
//!         entity: "order/1".into(),
//!         event_time: Some(42),
//!         operation: Operation::Put { payload: "paid".into() },
//!     }],
//! };
//! let saved = db.transact(&base, &order)?;
//! let cursor = db.subscribe("warehouse")?;
//! db.relocate(saved.position, Placement::Online, Encoding::Framed)?;
//! drop(db);
//!
//! let mut db = Engine::open(&path)?;
//! assert_eq!(db.transact(&base, &order)?, saved);
//! assert_eq!(db.replay(cursor, 1)?, vec![saved]);
//! let delivery = db.deliver("warehouse", 1)?;
//! assert_eq!(db.acknowledge(&delivery)?.after, 1);
//! # Ok(())
//! # }
//! ```

mod banks;
mod catalog;
#[cfg(test)]
mod clasp;
#[cfg(test)]
mod crash;
mod disk;
#[cfg(test)]
mod eyelet;
mod guard;
mod journal;
mod packs;
mod read;
#[cfg(test)]
mod skein;
mod stream;
mod transaction;
mod tree;

use catalog::Session;
use disk::{Blob, Disk, Lane};
use qoredb::{StoreId, TransactionOutcome, TransactionRequest, Version};
pub use read::RangePage;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};
pub use stream::Delivery;

pub type Result<T> = std::result::Result<T, Error>;
pub const MAX_GROUP: usize = 8;
pub const MAX_DEPTH: u8 = 16;
pub const MAX_PAGE: usize = 256;
const MAX_PACK: usize = 16 << 20;
const MAX_REPLY: usize = 32 << 20;
const SCHEMA: &str = "qoredb-labs/keel/v1";
const INDEX_SCHEMA: &str = "qoredb-labs/keel/v2";
const DARN_SCHEMA: &str = "qoredb-labs/keel/v3";
pub const INDEX_BANK_BYTES: u64 = 72 * 1024;
pub const INDEX_PAIRS_PER_EXTENT: u64 = 128;

/// Creation-time choice, never inferred from file names. Loose is Keel v1.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IndexLayout {
    #[default]
    Loose,
    /// Compact binary nodes, still one immutable file per changed node.
    Compact,
    /// Same codec, two alternating banks per live node of the upsert-only tree.
    Paired,
    /// Paired storage with a checked one-generation change mask per page.
    Darn,
}

/// Handle-local strategy for preparing a complete unselected bank.
/// No choice permits a partial readback or changes an existing format.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum BankWrite {
    Whole,
    /// Inspect the inactive bytes, then write only differing spans.
    Compare,
    /// Use the previous change and this change, without probing the target.
    Darn,
}

impl IndexLayout {
    fn loose(&self) -> bool {
        *self == Self::Loose
    }
    fn schema(self) -> &'static str {
        match self {
            Self::Loose => SCHEMA,
            Self::Compact | Self::Paired => INDEX_SCHEMA,
            Self::Darn => DARN_SCHEMA,
        }
    }
    fn banked(self) -> bool {
        matches!(self, Self::Paired | Self::Darn)
    }
    fn strategy(self) -> BankWrite {
        if self == Self::Darn {
            BankWrite::Darn
        } else {
            BankWrite::Whole
        }
    }
}

fn no_pairs(pairs: &u64) -> bool {
    *pairs == 0
}

#[derive(Debug)]
pub enum Error {
    Invalid(&'static str),
    Limit(&'static str),
    Corrupt(&'static str),
    Busy,
    RequestConflict,
    NeedsRecovery,
    /// Reopen and retry the same intent. Never assume nonpublication.
    OutcomeUnknown(String),
    Io(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(s) => write!(f, "invalid input: {s}"),
            Self::Limit(s) => write!(f, "limit: {s}"),
            Self::Corrupt(s) => write!(f, "invalid store evidence: {s}"),
            Self::Busy => f.write_str("store is already open"),
            Self::RequestConflict => f.write_str("request ID already bound to a different intent"),
            Self::NeedsRecovery => f.write_str("store must be reopened"),
            Self::OutcomeUnknown(s) => write!(f, "outcome unknown; reopen before retry: {s}"),
            Self::Io(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}
impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        Self::Corrupt("invalid encoding")
    }
}

/// All three directories must be new on creation and private to this store.
/// Pass distinct mounts where available. Paths do not certify independence.
#[derive(Clone, Debug)]
pub struct Layout {
    pub home: PathBuf,
    pub replica: PathBuf,
    pub online: PathBuf,
}

impl Layout {
    pub fn local(path: impl AsRef<Path>) -> Self {
        let home = path.as_ref().to_owned();
        Self {
            replica: home.join("replica"),
            online: home.join("online"),
            home,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub store_id: StoreId,
    pub branch: String,
    pub sequence: u64,
}

/// The base cut is part of the retry identity, even for a non-write.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Submission {
    pub base: Pin,
    pub request: TransactionRequest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    /// Domain-wide position; includes read-only and rejected decisions.
    pub position: u64,
    pub branch: String,
    pub outcome: TransactionOutcome,
    pub events: Vec<Version>,
    pub conditions: Vec<qoredb::Condition>,
    intent: String,
}

/// Position zero precedes the first decision. Neither field names a file.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    pub store_id: StoreId,
    pub after: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Placement {
    Hot,
    Online,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Encoding {
    Json,
    Framed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PackInfo {
    pub first: u64,
    pub decisions: u8,
    pub placement: Placement,
    pub encoding: Encoding,
    pub bytes_per_copy: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Info {
    pub store_id: StoreId,
    pub revision: u64,
    pub decisions: u64,
    pub committed: u64,
    pub events: u64,
    pub branches: u64,
    pub consumers: u64,
    pub packs: u64,
    /// Placement, exact requests and branch state, respectively.
    pub heights: [u32; 3],
}

/// Logical file traffic since this handle opened, not device counters.
#[derive(Default, Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Work {
    pub index_reads: u64,
    pub index_read_bytes: u64,
    /// Candidate page versions, regardless of how many spans were written.
    pub index_writes: u64,
    /// Bytes sent by positioned writes, including any corrective writes.
    pub index_write_bytes: u64,
    pub index_frame_bytes: u64,
    pub index_readback_bytes: u64,
    pub index_probe_reads: u64,
    pub index_probe_bytes: u64,
    pub index_ranges: u64,
    pub index_partial_pages: u64,
    pub index_predecessor_peak: u64,
    pub index_repair_pages: u64,
    pub index_repair_bytes: u64,
    pub index_repair_syncs: u64,
    pub index_write_512: u64,
    pub index_write_4096: u64,
    pub index_read_512: u64,
    pub index_read_4096: u64,
    pub index_readback_512: u64,
    pub index_readback_4096: u64,
    pub index_probe_512: u64,
    pub index_probe_4096: u64,
    pub index_syncs: u64,
    pub index_dir_syncs: u64,
    pub index_created: u64,
    pub index_reused: u64,
    pub index_retired: u64,
    pub index_retired_bytes: u64,
    pub directory_syncs: u64,
    pub control_syncs: u64,
    pub pack_syncs: u64,
    pub pack_reads: u64,
    pub pack_read_bytes: u64,
    pub pack_writes: u64,
    pub pack_write_bytes: u64,
    pub readback_bytes: u64,
    pub control_read_bytes: u64,
    pub control_write_bytes: u64,
    pub fallback_reads: u64,
    pub retired_files: u64,
    pub retired_bytes: u64,
    pub switches: u64,
    pub recovered_switches: u64,
    pub rolled_back_switches: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Head {
    schema: String,
    domain: StoreId,
    revision: u64,
    positions: u64,
    commits: u64,
    events: u64,
    branches: u64,
    main: u64,
    consumers: u64,
    packs: u64,
    order: tree::Root,
    requests: tree::Root,
    state: tree::Root,
    #[serde(default, skip_serializing_if = "IndexLayout::loose")]
    index: IndexLayout,
    #[serde(default, skip_serializing_if = "no_pairs")]
    pairs: u64,
    #[cfg(test)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    eyelet: Option<eyelet::Route>,
}

/// Owns a Linux exclusive lock for its entire lifetime. No physical references
/// escape a call. Other callers can serialize access through a Mutex.
pub struct Engine {
    disk: Disk,
    head: Head,
    fenced: bool,
}

impl Engine {
    pub fn create(root: impl AsRef<Path>) -> Result<Self> {
        Self::create_at(Layout::local(root))
    }
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        Self::open_at(Layout::local(root))
    }

    pub fn create_at(layout: Layout) -> Result<Self> {
        Self::create_with_index(layout, IndexLayout::Loose)
    }

    /// Create a fresh engine with the chosen index format. Reopening a
    /// store never changes formats or makes a second copy of the catalog.
    pub fn create_with_index(layout: Layout, index: IndexLayout) -> Result<Self> {
        Self::create_inner(
            layout,
            index,
            #[cfg(test)]
            None,
        )
    }

    fn create_inner(
        layout: Layout,
        index: IndexLayout,
        #[cfg(test)] eyelet: Option<eyelet::Route>,
    ) -> Result<Self> {
        let (mut disk, domain) = Disk::create(layout)?;
        let head = Head {
            schema: index.schema().into(),
            index,
            pairs: 0,
            #[cfg(test)]
            eyelet,
            domain,
            revision: 0,
            positions: 0,
            commits: 0,
            events: 0,
            branches: 1,
            main: 0,
            consumers: 0,
            packs: 0,
            order: tree::Root::default(),
            requests: tree::Root::default(),
            state: tree::Root::default(),
        };
        disk.initialize(&head)?;
        disk.strategy = index.strategy();
        Ok(Self {
            disk,
            head,
            fenced: false,
        })
    }

    pub fn open_at(layout: Layout) -> Result<Self> {
        let (mut disk, domain) = Disk::open(layout)?;
        let head = disk.recover(domain)?;
        disk.strategy = head.index.strategy();
        Ok(Self {
            disk,
            head,
            fenced: false,
        })
    }

    pub fn work(&self) -> Work {
        self.disk.work
    }
    pub fn index_layout(&self) -> IndexLayout {
        self.head.index
    }
    pub fn bank_write(&self) -> BankWrite {
        self.disk.strategy
    }

    /// Reset on reopen. Compare is available on either banked format;
    /// Darn requires v3's mask. All writers keep that mask current.
    pub fn set_bank_write(&mut self, strategy: BankWrite) -> Result<()> {
        self.healthy()?;
        if match strategy {
            BankWrite::Whole => false,
            BankWrite::Compare => !self.head.index.banked(),
            BankWrite::Darn => self.head.index != IndexLayout::Darn,
        } {
            return Err(Error::Invalid("unsupported index write strategy"));
        }
        self.disk.strategy = strategy;
        Ok(())
    }
    /// Selected pair watermark; zero for file-per-page indexes.
    pub fn index_pairs(&self) -> u64 {
        self.head.pairs
    }
    pub fn info(&self) -> Result<Info> {
        self.healthy()?;
        let h = &self.head;
        Ok(Info {
            store_id: h.domain,
            revision: h.revision,
            decisions: h.positions,
            committed: h.commits,
            events: h.events,
            branches: h.branches,
            consumers: h.consumers,
            packs: h.packs,
            heights: [h.order.height(), h.requests.height(), h.state.height()],
        })
    }

    fn healthy(&self) -> Result<()> {
        if self.fenced {
            return Err(Error::NeedsRecovery);
        }
        Ok(())
    }

    fn run<T>(&mut self, f: impl FnOnce(&mut Session<'_>) -> Result<T>) -> Result<T> {
        self.healthy()?;
        let mut s = Session::new(&mut self.disk, &self.head);
        let result = f(&mut s);
        if matches!(result, Err(Error::Io(_) | Error::Corrupt(_))) {
            self.fenced = true;
        }
        let value = result?;
        if s.dirty() {
            self.fenced = true;
            self.head = s
                .finish(&self.head)
                .map_err(|e| Error::OutcomeUnknown(e.to_string()))?;
            self.fenced = false;
        }
        Ok(value)
    }
}

fn id(s: &str) -> Result<()> {
    if s.is_empty() || s.len() > qoredb::MAX_ID_BYTES {
        return Err(Error::Invalid("ID length must be 1..=256 bytes"));
    }
    Ok(())
}

fn add(x: u64, y: u64) -> Result<u64> {
    x.checked_add(y).ok_or(Error::Limit("counter exhausted"))
}
