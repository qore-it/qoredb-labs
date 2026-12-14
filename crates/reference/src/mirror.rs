//! Rebuildable branch-specific data on two physical units.
//!
//! A mirror consumes the authorized quorum feed for one branch and serves
//! points, pages and history from its own stored projection. It never answers
//! from the source's native projection; the source is consulted only to
//! authenticate a pinned view and to admit new deliveries.

mod delivery;
mod layout;
mod maintenance;
mod query;
mod replay;
pub(crate) use replay::assemble;
#[cfg(test)]
mod tests;
mod verify;

use std::collections::BTreeSet;
use std::path::Path;

use qoredb::handoff::branches::{Hit, Point, Query, Select, View};
use qoredb::quorum::{Leader, Network};
use qoredb::{CompressionPolicy, Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::Result;

/// Declared growth trigger for switching from format one to format two.
pub const SPLIT_AFTER: usize = 12;
const FORMAT_VERSION: u32 = 1;
pub(super) const MARKER: u8 = u8::MAX;

/// One complete pinned view and the local cut that covers it.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ViewRecord {
    pub(super) view: View,
    pub(super) local: u64,
}

/// Durable identity and coverage pointer, replaced only by an atomic seal.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RootState {
    pub(super) version: u32,
    pub(super) format: u8,
    pub(super) branch: u32,
    pub(super) actor: u32,
    pub(super) views: Vec<ViewRecord>,
    pub(super) current: usize,
    pub(super) deliveries: u64,
    pub(super) pack_cursor: u64,
    pub(super) move_cursor: u64,
    pub(super) audit_cursor: u64,
    #[serde(default)]
    pub(super) packs: u64,
    #[serde(default)]
    pub(super) moves: u64,
    #[serde(default)]
    pub(super) audited: u64,
    #[serde(default)]
    pub(super) writes: u64,
}

/// Per-slot metadata in each unit: the chronological source slot and its docs.
#[derive(Clone, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct SlotMeta {
    pub(super) local: u64,
    pub(super) unit: u8,
    pub(super) position: u64,
    pub(super) branch: u32,
    pub(super) request: u64,
    pub(super) docs: Vec<DocRef>,
}

/// Preserved source identity row, including the local mutation ordinal.
#[derive(Clone, Copy, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct DocRef {
    pub(super) key: u8,
    pub(super) ordinal: u16,
}

/// Session counters reported by `stats`.
#[derive(Default)]
pub(super) struct Counters {
    pub(super) writes: std::cell::Cell<u64>,
    pub(super) audited: std::cell::Cell<u64>,
    pub(super) packs: std::cell::Cell<u64>,
    pub(super) moves: std::cell::Cell<u64>,
    pub(super) docs: std::cell::Cell<u64>,
    pub(super) redacted: std::cell::Cell<u64>,
    pub(super) feed_pages: std::cell::Cell<u64>,
    pub(super) feed_deliveries: std::cell::Cell<u64>,
    pub(super) reused: std::cell::Cell<u64>,
    pub(super) query_docs: std::cell::Cell<u64>,
    pub(super) verify_docs: std::cell::Cell<u64>,
}

/// A durable, rebuildable mirror of one branch on two physical units.
pub struct Mirror {
    pub(super) store: Store,
    pub(super) format: u8,
    pub(super) branch: u32,
    pub(super) actor: u32,
    pub(super) views: Vec<ViewRecord>,
    pub(super) current: usize,
    pub(super) deliveries: u64,
    pub(super) keys: BTreeSet<u8>,
    pub(super) branches: BTreeSet<u32>,
    pub(super) pack_cursor: u64,
    pub(super) move_cursor: u64,
    pub(super) audit_cursor: u64,
    pub(super) counters: Counters,
    pub(super) broken: Option<String>,
}

impl Mirror {
    /// Creates a materialization at `dir` and replays the authorized feed up to
    /// `target`. The directory must not already hold a mirror.
    pub fn create<N: Network>(
        dir: &Path,
        leader: &Leader<N>,
        actor: u32,
        target: &View,
        format: u8,
        policy: &dyn CompressionPolicy,
    ) -> Result<Self> {
        replay::create(dir, leader, actor, target, format, policy)
    }

    /// Opens an existing mirror and validates its coverage by replay.
    pub fn open<N: Network>(dir: &Path, leader: &Leader<N>, actor: u32) -> Result<Self> {
        replay::open(dir, leader, actor)
    }

    /// Incrementally catches up to a newer authenticated pin on this branch.
    pub fn advance<N: Network>(
        &mut self,
        leader: &Leader<N>,
        target: &View,
        policy: &dyn CompressionPolicy,
    ) -> Result<()> {
        replay::advance(self, leader, target, policy)
    }

    /// The newest complete pinned view this mirror covers.
    pub fn view(&self) -> &View {
        &self.views[self.current].view
    }

    /// Visible delivered positions, excluding seals and skipped source slots.
    pub fn len(&self) -> usize {
        usize::try_from(self.deliveries).unwrap_or(usize::MAX)
    }

    pub fn is_empty(&self) -> bool {
        self.deliveries == 0
    }

    pub fn format(&self) -> u8 {
        self.format
    }

    /// Serves one key for a recorded pinned view from the stored projection.
    pub fn point<N: Network>(
        &self,
        leader: &Leader<N>,
        actor: u32,
        view: &View,
        key: u8,
        sel: Select,
    ) -> Result<Point> {
        query::point(self, leader, actor, view, key, sel)
    }

    /// Returns every sorted hit for pagination outside the library.
    pub fn hits<N: Network>(
        &self,
        leader: &Leader<N>,
        actor: u32,
        view: &View,
        q: &Query,
    ) -> Result<Vec<Hit>> {
        query::hits(self, leader, actor, view, q)
    }

    /// Durable footprint, fragment work and session counters.
    pub fn stats(&self) -> Result<Value> {
        let info = layout::storage(self.store.info())?;
        let work = layout::storage(qoredb::two_unit::payload_work(&self.store))?;
        let counters = &self.counters;
        Ok(json!({
            "deliveries": self.deliveries,
            "moves": counters.moves.get(),
            "packs": counters.packs.get(),
            "audited": counters.audited.get(),
            "writes": counters.writes.get(),
            "frame_bytes": info.stored_frame_bytes,
            "opens": work.fragment_opens,
            "read_bytes": work.stored_bytes_read,
            "format": self.format,
            "branch": self.branch,
            "views": self.views.len(),
            "keys": self.keys.len(),
            "source_through": self.view().cut.through,
            "local_head": info.head,
            "work": {
                "feed_pages": counters.feed_pages.get(),
                "feed_deliveries": counters.feed_deliveries.get(),
                "reused_slots": counters.reused.get(),
                "query_docs": counters.query_docs.get(),
                "verify_docs": counters.verify_docs.get(),
                "docs": counters.docs.get(),
                "redacted": counters.redacted.get(),
            },
            "useful": {
                "deliveries": self.deliveries,
                "keys": self.keys.len(),
                "stored_docs": counters.docs.get(),
                "redacted_docs": counters.redacted.get(),
            },
        }))
    }

    /// Compares the full stored coverage against the source feed and audits
    /// every local transaction.
    pub fn verify<N: Network>(&self, leader: &Leader<N>) -> Result<()> {
        verify::verify(self, leader)
    }

    pub(super) fn check_live(&self) -> Result<()> {
        match &self.broken {
            Some(reason) => Err(format!("mirror requires reopen: {reason}")),
            None => Ok(()),
        }
    }
}
