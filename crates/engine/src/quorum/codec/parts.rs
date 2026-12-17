//! Record shapes stored in one atomic ledger value plus immutable parts.

use serde::{Deserialize, Serialize};

use super::{Command, Failure, Head, LANES, Result};
use crate::handoff::branches::{Action, Edit, View};

/// One durable acceptance record. The parent stores one value atomically.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Stored {
    Complete {
        prior: Head,
        command: Command,
    },
    Staged {
        key: String,
        verdict: crate::quorum::Verdict,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        batch: Option<String>,
    },
    Detached(Detached),
    Participant(Participant),
}

/// Metadata plus lane digests; value bytes never appear here.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Detached {
    pub(super) prior: Head,
    pub(super) guard: String,
    pub(super) id: u64,
    pub(super) actor: u32,
    pub(super) base: View,
    pub(super) body: Body<Slot>,
    pub(super) lanes: [Option<Ref>; LANES],
}

/// Per-lane ticket with the evidence needed to reassemble the request.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Participant {
    pub(super) prior: Head,
    pub(super) guard: String,
    pub(super) total: u32,
    pub(super) lanes: [Option<Ref>; LANES],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Body<T> {
    Writes(Vec<T>),
    Control(Action),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Slot {
    pub(super) lane: u8,
    pub(super) at: u32,
    pub(super) key: u8,
    pub(super) time: i64,
    pub(super) tag: Tag,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub(super) ord: u32,
    pub(super) key: u8,
    pub(super) time: i64,
    pub(super) tag: Tag,
    pub(super) value: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Ref {
    pub(super) key: String,
    pub(super) count: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Fragment {
    pub(super) guard: String,
    pub(super) lane: u8,
    pub(super) values: Vec<Option<String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Ticket {
    pub(super) lane: u8,
    pub(super) guard: String,
    pub(super) slot: u64,
    pub(super) id: u64,
    pub(super) actor: u32,
    pub(super) base: View,
    pub(super) count: u32,
    pub(super) body: Body<Entry>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Tag {
    Put,
    Delete,
    Restore,
    Denied,
    Erased,
}

impl Tag {
    pub(super) fn of(edit: &Edit) -> Self {
        match edit {
            Edit::Put(_) => Self::Put,
            Edit::Delete(_) => Self::Delete,
            Edit::Restore(_) => Self::Restore,
            Edit::Denied => Self::Denied,
            Edit::Erased => Self::Erased,
        }
    }

    pub(super) fn edit(self, value: Option<String>) -> Result<Edit> {
        match (self, value) {
            (Self::Put, Some(value)) => Ok(Edit::Put(value)),
            (Self::Delete, Some(value)) => Ok(Edit::Delete(value)),
            (Self::Restore, Some(value)) => Ok(Edit::Restore(value)),
            (Self::Denied, None) => Ok(Edit::Denied),
            (Self::Erased, None) => Ok(Edit::Erased),
            _ => Err(Failure::Corrupt),
        }
    }
}
