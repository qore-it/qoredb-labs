//! The seventeen documented `code_window` fields and their own invariants.
use super::layout::Mode;
use super::{WINDOW_FIELDS, ensure, invalid};
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `true` for a JSON null or a non-negative integer.
fn mask_or_null(value: &Value) -> bool {
    value.is_null() || value.as_u64().is_some()
}

fn legacy(label: &str) -> bool {
    matches!(label, "digest" | "cycle" | "balanced")
}

/// The last chosen mask, or null before the first counted decision. The key is
/// required: an absent field is not the same report as a null one.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub(crate) struct Mask(pub Option<u64>);

fn required_mask<'de, D>(deserializer: D) -> Result<Mask, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Mask(Option::<u64>::deserialize(deserializer)?))
}

/// The visible-window accounting one coded binding reports.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Window {
    pub store_id: [u8; 16],
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    /// `online`, `window`, or a legacy policy that counts nothing.
    pub mode: String,
    pub limit: u64,
    pub decisions: u64,
    pub visible_ranges: u64,
    pub preview_ranges: u64,
    pub preview_bytes: u64,
    pub max_visible: u64,
    pub max_backlog: u64,
    pub edits: u64,
    pub planning_us: u64,
    pub max_planning_us: u64,
    pub last_visible: u64,
    #[serde(deserialize_with = "required_mask")]
    pub last_mask: Mask,
}

impl Window {
    pub(crate) fn parse(value: Value) -> Result<Self, GoalError> {
        let fields = value
            .as_object()
            .ok_or_else(|| invalid("the reply is not an object"))?
            .len();
        if fields != WINDOW_FIELDS {
            return Err(invalid(
                "the reply does not carry the 17 documented window fields",
            ));
        }
        if !value.get("last_mask").is_some_and(mask_or_null) {
            return Err(invalid("last_mask must be a mask or null"));
        }
        let reply: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("the window reply shape is wrong: {error}")))?;
        reply.check()?;
        Ok(reply)
    }

    /// The horizon one policy documents, or `None` for a legacy policy.
    pub(crate) fn horizon(&self) -> Option<Mode> {
        match self.mode.as_str() {
            label if label == Mode::Online.label() => Some(Mode::Online),
            label if label == Mode::Window.label() => Some(Mode::Window),
            _ => None,
        }
    }

    /// Every invariant any counted or drained window must keep. The planning
    /// times are observed and vary by run, so only their own bounds apply.
    pub(crate) fn check(&self) -> Result<(), GoalError> {
        ensure(
            self.external_through <= self.head
                && self.external_ranges <= self.external_through
                && self.external_through.div_ceil(256) <= self.external_ranges,
            "the window prefix exceeds the head or its range count",
        )?;
        ensure(
            match self.horizon() {
                Some(mode) => !legacy(&self.mode) && self.limit == u64::from(mode.limit()),
                None => legacy(&self.mode) && self.limit == 0,
            },
            "the window names a limit that disagrees with its policy",
        )?;
        let folded = u128::from(self.decisions)
            .checked_mul(u128::from(self.max_planning_us))
            .ok_or_else(|| invalid("the planning bound overflowed"))?;
        ensure(
            u128::from(self.max_planning_us) <= u128::from(self.planning_us)
                && u128::from(self.planning_us) <= folded,
            "the planning times exceed one decision's own maximum",
        )?;
        if self.decisions == 0 {
            return ensure(
                [
                    self.visible_ranges,
                    self.preview_ranges,
                    self.preview_bytes,
                    self.max_visible,
                    self.max_backlog,
                    self.edits,
                    self.planning_us,
                    self.max_planning_us,
                    self.last_visible,
                ]
                .iter()
                .all(|value| *value == 0)
                    && self.last_mask.0.is_none(),
                "a reset window still counted placement work",
            );
        }
        let visible = u128::from(self.decisions)
            .checked_mul(u128::from(self.limit))
            .ok_or_else(|| invalid("the visible-range bound overflowed"))?;
        ensure(
            self.limit > 0
                && self.visible_ranges >= self.decisions
                && u128::from(self.visible_ranges) <= visible
                && (1..=self.limit).contains(&self.max_visible)
                && (1..=self.max_visible).contains(&self.last_visible)
                && self.last_mask.0.is_some_and(|mask| mask < 16)
                && (1..=self.head).contains(&self.max_backlog)
                && u128::from(self.preview_ranges) <= visible,
            "the window counted more or fewer visible ranges than its horizon",
        )
    }

    /// Every documented field except the observed planning times, compared
    /// exactly. The planning times keep only their own bounds from `check`.
    pub(crate) fn same_counters(&self, other: &Self) -> bool {
        self.store_id == other.store_id
            && self.head == other.head
            && self.external_through == other.external_through
            && self.external_ranges == other.external_ranges
            && self.mode == other.mode
            && self.limit == other.limit
            && self.decisions == other.decisions
            && self.visible_ranges == other.visible_ranges
            && self.preview_ranges == other.preview_ranges
            && self.preview_bytes == other.preview_bytes
            && self.max_visible == other.max_visible
            && self.max_backlog == other.max_backlog
            && self.edits == other.edits
            && self.last_visible == other.last_visible
            && self.last_mask == other.last_mask
    }

    /// The reply must name the store the checks opened and its sealed head.
    pub(crate) fn bound(&self, store: [u8; 16], head: u64) -> Result<(), GoalError> {
        ensure(
            self.store_id == store && self.head == head,
            "the window reply names another store or head",
        )
    }

    /// Whether a fresh bind counted the decisions of this store.
    pub(crate) fn counted(&self) -> bool {
        self.decisions != 0
    }
}
