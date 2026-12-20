//! Fixed three-member replication experiment. Trusted peers, one unresolved slot.

mod bands;
mod codec;
pub mod indexed;
pub mod live;
pub mod parcel;
mod protected;
mod replica;
mod service;
mod storage;
#[cfg(test)]
mod tests;

use crate::handoff::Pin;
use crate::handoff::branches::{
    self, Cursor, Delivery, Hit, Page, Point, Query, Request, Select, View, tx,
};
use crate::handoff::owner::digest;
use crate::{Receipt, StoreId};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub use branches::PublicationWork;
pub use replica::closure::Activation;
pub use replica::closure::vote::VotePath;
pub use replica::closure::{Closure, ClosureState, ClosureWork};
pub use replica::cut::CutWork;
pub use replica::publication::{Projection, Publication};
pub use replica::staged::IntentIo;
pub use replica::wave::WavePath;
pub use replica::{Replica, VoteAudit};
pub use service::cut::{CutMode, PreparedCut};
pub use service::interactive::{Span, Transaction};
pub use service::prepared::{Deposit, Preparation, Prepared};
pub use service::staged::Staged;
pub use service::vote::WindowMode;
pub use service::wave::WaveTrain;
pub use service::{
    Completion, CompletionPort, Leader, Network, Owner, OwnerStats, PollPeers, QuorumLayout,
    Resident, Submitted, Ticket,
};
pub use storage::{Replacement, bootstrap, replace};
pub use tx::{Batch, CheckWork, Decision, Mode, Recheck, ValidationWork, Verdict};

const MAX_TAIL: u64 = 8;
type Result<T> = std::result::Result<T, Failure>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Failure {
    Unavailable,
    Invalid,
    Stale,
    Corrupt,
    NoQuorum,
    Unknown,
    Limit,
    Rejected(branches::Error),
}

impl From<crate::Error> for Failure {
    fn from(e: crate::Error) -> Self {
        match e {
            crate::Error::Corrupt(_) | crate::Error::RequestConflict => Self::Corrupt,
            crate::Error::OutcomeUnknown(_) => Self::Unknown,
            crate::Error::Limit(_) => Self::Limit,
            _ => Self::Unavailable,
        }
    }
}

impl From<branches::Error> for Failure {
    fn from(e: branches::Error) -> Self {
        Self::Rejected(e)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Design {
    Complete,
    Detached,
    Participant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub domain: StoreId,
    pub generation: u64,
    pub design: Design,
    pub placement: [u8; 3],
}

impl Config {
    fn check(&self) -> Result<()> {
        let [x, y, z] = self.placement;
        if self.generation == 0 || x == y || y == z || x == z {
            return Err(Failure::Invalid);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    pub actor: u32,
    pub request: Request,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Head {
    pub slot: u64,
    pub digest: String,
    pub policy: u64,
}

impl Head {
    fn initial(domain: StoreId) -> Self {
        Self {
            slot: 0,
            digest: digest(&domain.to_string()),
            policy: 0,
        }
    }

    fn advance(&self, cmd: &Command) -> Result<Self> {
        if let branches::Action::Checked(checked) = &cmd.request.action
            && checked.linked
        {
            let input = &checked.input;
            if cmd.actor != input.actor
                || cmd.request.id != input.id
                || cmd.request.base != input.base
            {
                return Err(Failure::Corrupt);
            }
            input.check().map_err(|_| Failure::Corrupt)?;
            return self.advance_link(&service::staged::address(input)?, checked.verdict);
        }
        let slot = self.slot.checked_add(1).ok_or(Failure::Limit)?;
        let policy = if matches!(cmd.request.action, branches::Action::Policy(_)) {
            slot
        } else {
            self.policy
        };
        Ok(Self {
            slot,
            policy,
            digest: digest(&encode(&(self, cmd))?),
        })
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
struct Accepted {
    term: u64,
    next: Head,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prefix: Option<Vec<Head>>,
}

impl Accepted {
    fn width(&self) -> u64 {
        1 + self.prefix.as_ref().map_or(0, |p| p.len() as u64)
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
struct Status {
    config: Config,
    member: u8,
    term: u64,
    head: Head,
    accepted: Option<Accepted>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    enrollment: Option<live::Enrollment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    volumes: Option<[StoreId; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bands: Option<Box<bands::Seal>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    body_log: Option<StoreId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    catalog: Option<Box<replica::wave::Root>>,
}

impl Status {
    fn sealed(&self) -> bool {
        self.enrollment
            .as_ref()
            .is_some_and(|e| e.generation != self.config.generation)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Read {
    View(u32, Option<Pin>),
    At(u32, u64),
    Page(View, Query, Option<Cursor>, usize),
    Point(View, u8, Select),
    Feed(View, Option<Cursor>, usize),
    Follow(View, View, usize),
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub enum Answer {
    View(View),
    Hits(Page<Hit>),
    Point(Point),
    Feed(Page<Delivery>),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Call {
    Promise,
    Inspect,
    Grant(Head, u32, u32, u64),
    Slices(Head, Box<indexed::Slices>),
    Validate(Head, Command),
    Accept(Head, Command),
    Learn(Head, [u8; 2]),
    Fetch(u64),
    CatchUp(Record),
    Read(Head, u32, Read),
    Observe(Head, u32, View, u8, Select),
    Plan(Head, Mode, Vec<tx::Input>),
    Window(Head, Vec<tx::Input>),
    DepositInputs(Head, Vec<tx::Input>),
    BindInputs(Head, Vec<String>),
    VoteInputs(Head, Head, Vec<(String, Verdict)>),
    Prepare(Head, Preparation, Vec<Command>),
    Select(String),
    Activate(String, [u8; 2]),
    StageRun(Head, Vec<Command>),
    DraftRun(Head, Vec<Command>),
    Ballot(Head, Vec<tx::Input>, bool),
    Precheck(Head, Vec<tx::Input>),
    Recheck(Head, Vec<tx::Input>, Recheck),
    Offer(Head, CutMode, Vec<tx::Input>),
    Publish(Head, String),
    StageWaves(Head, Vec<Vec<tx::Input>>),
    AwaitWave(Head, String, u8),
    VoteWave(Head, String, u8),
    RecoverRun(Head),
    LearnRun(Head, [u8; 2]),
    CatchRun(Head, Vec<Record>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Record {
    prior: Head,
    command: Command,
    votes: [u8; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Packet {
    config: Config,
    member: u8,
    term: u64,
    call: Call,
}

impl Packet {
    pub fn is_accept(&self) -> bool {
        matches!(
            self.call,
            Call::Accept(..)
                | Call::StageRun(..)
                | Call::Select(..)
                | Call::VoteInputs(..)
                | Call::DraftRun(..)
                | Call::Ballot(..)
                | Call::Recheck(..)
                | Call::Publish(..)
                | Call::VoteWave(..)
        )
    }

    pub fn is_learning(&self) -> bool {
        matches!(
            self.call,
            Call::Learn(..) | Call::LearnRun(..) | Call::Activate(..)
        )
    }
}

#[derive(Debug, Serialize, Deserialize)]
enum Value {
    Status(Status, u64),
    Granted(Box<Status>, u32, u64, View),
    Valid(Option<Receipt>),
    Voted(Head),
    Certified(Head, Batch),
    Prechecked(Head, ValidationWork),
    Offered(Status, String, ValidationWork),
    Scheduled(Head, String),
    Available(Head, String, u8),
    Applied(Head, Receipt),
    Record(Record),
    Pending(Command),
    Answer(Answer),
    Planned(Batch),
    Deposited(String),
    Bound(Batch, Head),
    Ready(String, Deposit),
    Run(Vec<Command>),
    Closed(Head, Vec<Receipt>),
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Response {
    member: u8,
    config: Config,
    term: u64,
    value: Result<Value>,
}

impl Response {
    pub fn validation_work(&self) -> Option<ValidationWork> {
        match &self.value {
            Ok(Value::Prechecked(_, work) | Value::Offered(_, _, work)) => Some(*work),
            Ok(Value::Planned(batch) | Value::Bound(batch, _) | Value::Certified(_, batch)) => {
                Some(batch.work)
            }
            _ => None,
        }
    }

    pub fn fenced(&self) -> bool {
        matches!(self.value, Err(Failure::Stale))
    }
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
pub struct Work {
    pub promises: u64,
    pub votes: u64,
    pub learned: u64,
    pub staged: u64,
    pub copied: u64,
    pub replayed: u64,
    pub fetched: u64,
    pub ledger_bytes: u64,
    pub body_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub member: u8,
    pub term: u64,
    pub head: Head,
    pub pending: Option<Head>,
    pub ledger: u64,
    pub bodies: u64,
    pub projection: u64,
    pub work: Work,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Boundary {
    Accepted,
    Applied,
}

fn encode<T: Serialize>(v: &T) -> Result<String> {
    serde_json::to_string(v).map_err(|_| Failure::Invalid)
}
