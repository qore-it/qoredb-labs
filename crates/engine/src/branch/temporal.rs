//! Bounded state and change queries over one pinned main or branch lineage.

mod cursor;
mod events;
mod walk;

use super::{BranchCut, BranchVersion, Snapshot};
use crate::types::{MAX_MUTATIONS, validate_id};
use crate::{Error, Operation, PageLimits, Result, Selector, Store, Version, schema};
use serde::{Deserialize, Serialize};

pub use cursor::range_cursor_sequence;

pub(super) fn state_at(
    view: &Snapshot,
    entity: &str,
    time: i64,
    decoded: &mut usize,
) -> Result<Option<(crate::VersionId, i64)>> {
    let indexed = schema::time::indexed(&view.read, view.main)?;
    let mut work = events::Work::default();
    work.decoded = *decoded;
    let selected = work.event(view, entity, events::Seek::State(time), indexed)?;
    *decoded = work.decoded;
    Ok(selected.map(|e| (e.id, e.time)))
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum RangeSelector {
    One(Selector),
    All,
    /// Recorded positions in [start, end), in recorded order per key.
    RecordedChanges {
        start: u64,
        end: u64,
    },
    /// Effective times in [start, end), in (event time, position) order per key.
    EventChanges {
        start: i64,
        end: i64,
    },
}

impl Default for RangeSelector {
    fn default() -> Self {
        Self::One(Selector::Latest)
    }
}

impl RangeSelector {
    pub(crate) fn label(self) -> String {
        match self {
            Self::One(s) => s.label(),
            Self::All => "all".into(),
            Self::RecordedChanges { start, end } => format!("changes:recorded:{start}:{end}"),
            Self::EventChanges { start, end } => format!("changes:event-time:{start}:{end}"),
        }
    }

    fn timed(self) -> bool {
        matches!(
            self,
            Self::One(Selector::EventTime(_)) | Self::EventChanges { .. }
        )
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RangeKind {
    Any,
    Live,
    Put,
    Restore,
    Delete,
}

#[derive(Debug, Default, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RangeQuery {
    pub selector: RangeSelector,
    /// Inclusive lower and exclusive upper key bounds, or a literal prefix.
    pub start: Option<String>,
    pub end: Option<String>,
    pub prefix: Option<String>,
    /// Defaults to live rows for state, all operations for history and changes.
    pub kind: Option<RangeKind>,
    /// Case-sensitive literal substring of the selected payload, never the delete reason.
    pub contains: Option<String>,
}

impl RangeQuery {
    pub fn validate(&self) -> Result<()> {
        for key in [&self.start, &self.end, &self.prefix].into_iter().flatten() {
            validate_id(key)?;
        }
        if self.prefix.is_some() && (self.start.is_some() || self.end.is_some()) {
            return Err(Error::Invalid("choose either a prefix or key bounds"));
        }
        if let (Some(start), Some(end)) = (&self.start, &self.end)
            && start >= end
        {
            return Err(Error::Invalid("range requires start < end"));
        }
        if self
            .contains
            .as_ref()
            .is_some_and(|s| !(1..=4096).contains(&s.len()))
        {
            return Err(Error::Invalid("payload filter must have 1..=4096 bytes"));
        }
        match self.selector {
            RangeSelector::RecordedChanges { start, end } if start == 0 || start >= end => {
                Err(Error::Invalid("recorded changes require 1 <= start < end"))
            }
            RangeSelector::EventChanges { start, end } if start >= end => {
                Err(Error::Invalid("event changes require start < end"))
            }
            RangeSelector::One(Selector::Exact(id))
                if id.transaction == 0 || usize::from(id.ordinal) >= MAX_MUTATIONS =>
            {
                Err(Error::Invalid("invalid exact range position"))
            }
            _ => Ok(()),
        }
    }

    fn kind(&self) -> RangeKind {
        self.kind.unwrap_or(match self.selector {
            RangeSelector::One(_) => RangeKind::Live,
            _ => RangeKind::Any,
        })
    }

    fn lower(&self) -> &str {
        self.prefix
            .as_deref()
            .or(self.start.as_deref())
            .unwrap_or("")
    }

    fn includes(&self, entity: &str) -> bool {
        entity >= self.lower()
            && self.end.as_deref().is_none_or(|end| entity < end)
            && self.prefix.as_ref().is_none_or(|p| entity.starts_with(p))
    }

    fn matches(&self, version: &Version) -> bool {
        let op = &version.operation;
        let matches = match self.kind() {
            RangeKind::Any => true,
            RangeKind::Live => !op.is_deleted(),
            RangeKind::Put => matches!(op, Operation::Put { .. }),
            RangeKind::Restore => matches!(op, Operation::Restore { .. }),
            RangeKind::Delete => op.is_deleted(),
        };
        matches
            && self
                .contains
                .as_ref()
                .is_none_or(|text| op.payload().is_some_and(|p| p.contains(text)))
    }
}

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RangePage {
    pub cut: BranchCut,
    pub selector: String,
    pub kind: RangeKind,
    pub items: Vec<BranchVersion>,
    pub next: Option<String>,
    pub examined: usize,
    pub decoded_bytes: usize,
    /// Extra index entries skipped because they belong to a later parent or cut.
    pub skipped: usize,
    /// Recorded versions checked for effective time on a legacy main index.
    pub verified_versions: usize,
}

impl Store {
    /// `cut` is obtained with `branch_pin` (use `"main"` for the root).
    /// Continue until `next` is `None`, including after an empty filtered page.
    pub fn query_range(
        &self,
        cut: &BranchCut,
        query: &RangeQuery,
        cursor: Option<&str>,
        limits: PageLimits,
    ) -> Result<RangePage> {
        query.validate()?;
        limits.validate()?;
        let resume = cursor
            .map(|token| cursor::resume(token, cut, query))
            .transpose()?;
        self.observe(|| {
            let view = Snapshot::at(self, cut)?;
            let indexed = if query.selector.timed() {
                schema::time::indexed(&view.read, view.main)?
            } else {
                schema::time::check_history(&view.read, view.main)?;
                false
            };
            walk::read(&view, query, resume, limits, indexed)
        })
    }
}
