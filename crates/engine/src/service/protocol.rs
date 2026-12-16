use crate::{
    BranchCut, CommitRequest, Condition, Cut, Error, Mutation, PageLimits, RangeQuery,
    RangeSelector, SearchOptions, SearchSelector, Selector, TransactionRequest, VersionId,
};
use serde::{Deserialize, Serialize};

pub const VERSION: u8 = 1;
pub const MAX_REQUEST: usize = 9 * 1024 * 1024;
pub const MAX_RESPONSE: usize = 40 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Envelope<T> {
    pub v: u8,
    pub request: T,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreparedTransaction {
    pub base: Cut,
    pub request: TransactionRequest,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Info {},
    Maintenance {},
    Partitions {},
    Tier {},
    TierReads {},
    TierProofs {},
    TierCache {},
    TierMirror {},
    TierPool {},
    TierCode {},
    CodeScrub {},
    CodeScrubReturn {
        group: u8,
    },
    CodePlacement {},
    CodeWindow {},
    CodeExtents {},
    CodeWorkers {},
    CodeReplay {
        after: u64,
        ranges: usize,
    },
    Compaction {},
    Packing {},
    PackingPlan {},
    CommitStats {},
    Pin {
        branch: String,
        at: Option<u64>,
    },
    Commit {
        request: CommitRequest,
    },
    Outcome {
        id: String,
    },
    Transact {
        base: Cut,
        request: TransactionRequest,
    },
    BranchTransact {
        base: BranchCut,
        request: TransactionRequest,
    },
    BranchOutcome {
        branch: String,
        id: String,
    },
    Fork {
        name: String,
        base: BranchCut,
    },
    Branches {
        after: Option<String>,
        rows: usize,
    },
    Point {
        cut: BranchCut,
        entity: String,
        selector: Selector,
    },
    Range {
        cut: BranchCut,
        #[serde(default)]
        query: RangeQuery,
        cursor: Option<String>,
        #[serde(default)]
        limits: PageLimits,
    },
    History {
        cut: BranchCut,
        entity: String,
        after: u64,
        #[serde(default)]
        limits: PageLimits,
    },
    Feed {
        cut: BranchCut,
        after: u64,
        #[serde(default)]
        limits: PageLimits,
    },
    Audit {
        cut: BranchCut,
        after: u64,
        #[serde(default)]
        limits: PageLimits,
    },
    Search {
        cut: BranchCut,
        text: String,
        #[serde(default)]
        options: SearchOptions,
    },
    Subscribe {
        name: String,
        after: u64,
    },
    Subscription {
        name: String,
    },
    Poll {
        name: String,
        #[serde(default)]
        wait_ms: u64,
        #[serde(default)]
        limits: PageLimits,
    },
    Ack {
        name: String,
        token: String,
    },
    Begin {
        id: String,
    },
    TxPoint {
        entity: String,
        selector: Selector,
    },
    TxRange {
        #[serde(default)]
        query: RangeQuery,
        cursor: Option<String>,
        #[serde(default)]
        limits: PageLimits,
    },
    TxSearch {
        text: String,
        #[serde(default)]
        options: SearchOptions,
    },
    TxRequire {
        condition: Condition,
    },
    TxWrite {
        mutation: Mutation,
    },
    TxPrepare {},
    TxCommit {},
    TxAbort {},
    Shutdown {},
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fault {
    pub code: String,
    pub message: String,
}

impl Fault {
    pub(super) fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        let code = match error {
            Error::Invalid(_) => "invalid",
            Error::Limit(_) => "limit",
            Error::Unsupported(_) => "unsupported",
            Error::RequestConflict => "request_conflict",
            Error::Io(_) => "io",
            Error::Corrupt(_) => "corrupt",
            Error::Storage(_) => "storage",
            Error::NeedsRecovery => "needs_recovery",
            Error::OutcomeUnknown(_) => "outcome_unknown",
            Error::FullRepairRequired => "full_repair_required",
        };
        Self::new(code, error.to_string())
    }
}

impl From<Selector> for String {
    fn from(value: Selector) -> Self {
        value.label()
    }
}
impl From<RangeSelector> for String {
    fn from(value: RangeSelector) -> Self {
        value.label()
    }
}
impl From<SearchSelector> for String {
    fn from(value: SearchSelector) -> Self {
        value.label()
    }
}

fn number<T: std::str::FromStr>(s: &str) -> Result<T, &'static str> {
    s.parse().map_err(|_| "invalid selector number")
}

impl TryFrom<String> for Selector {
    type Error = &'static str;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        match s.as_str() {
            "latest" => Ok(Self::Latest),
            "oldest" => Ok(Self::Oldest),
            _ => {
                if let Some(t) = s.strip_prefix("event-time:") {
                    return Ok(Self::EventTime(number(t)?));
                }
                let (tx, ord) = s
                    .strip_prefix("exact:")
                    .and_then(|id| id.split_once(':'))
                    .ok_or("invalid point selector")?;
                let id = VersionId {
                    transaction: number(tx)?,
                    ordinal: number(ord)?,
                };
                if id.transaction == 0 || usize::from(id.ordinal) >= crate::MAX_MUTATIONS {
                    return Err("invalid exact version");
                }
                Ok(Self::Exact(id))
            }
        }
    }
}

impl TryFrom<String> for SearchSelector {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value == "all" {
            Ok(Self::All)
        } else {
            Selector::try_from(value).map(Self::One)
        }
    }
}

impl TryFrom<String> for RangeSelector {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        if let Some(rest) = value.strip_prefix("changes:") {
            let (axis, window) = rest.split_once(':').ok_or("missing changes window")?;
            let (a, b) = window.split_once(':').ok_or("missing changes bound")?;
            return match axis {
                "recorded" => Ok(Self::RecordedChanges {
                    start: number(a)?,
                    end: number(b)?,
                }),
                "event-time" => Ok(Self::EventChanges {
                    start: number(a)?,
                    end: number(b)?,
                }),
                _ => Err("unknown changes axis"),
            };
        }
        if value == "all" {
            Ok(Self::All)
        } else {
            Selector::try_from(value).map(Self::One)
        }
    }
}
