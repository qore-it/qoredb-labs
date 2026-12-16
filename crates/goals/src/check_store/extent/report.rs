//! The twelve documented `code_extents` fields, the fourteen documented
//! `code_workers` fields and their own invariants.
use super::{
    FILES_PER_EXTENT, MARKER_BYTES, MAX_WIDTH, REFERENCE_BYTES, batch, ensure, invalid, lanes,
    width,
};
use crate::check_store::tier_code::OBJECT_MAX;
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

const LAYOUT_FIELDS: usize = 12;
const WORKER_FIELDS: usize = 14;

/// One flat `code_extents` reply. A legacy coded binding groups nothing and
/// reports a width of zero with no census at all.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Layout {
    pub store_id: [u8; 16],
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub width: u64,
    pub durable: bool,
    pub extents: u64,
    pub files: u64,
    pub coded_bytes: u64,
    pub marker_bytes: u64,
    pub reference_bytes: u64,
}

impl Layout {
    pub(crate) fn parse(value: serde_json::Value) -> Result<Self, GoalError> {
        fields(&value, LAYOUT_FIELDS, "code_extents")?;
        let layout: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("the extent layout shape is wrong: {error}")))?;
        layout.check()?;
        Ok(layout)
    }

    pub(crate) fn check(&self) -> Result<(), GoalError> {
        ensure(
            self.external_through <= self.head
                && self.external_ranges <= self.external_through
                && self.external_through.div_ceil(256) <= self.external_ranges
                && (self.external_through == 0) == (self.external_bytes == 0),
            "the external prefix exceeds the head or its range count",
        )?;
        if self.width == 0 {
            ensure(!self.durable, "a grouped layout reports a nonzero width")?;
        } else {
            ensure(width(self.width), "the grouped width is outside 2..=256")?;
        }
        if !self.durable {
            return ensure(
                (self.width == 0 || self.external_ranges == 0)
                    && self.marker_bytes == 0
                    && self.reference_bytes == 0
                    && self.extents == 0
                    && self.files == 0
                    && self.coded_bytes == 0,
                "an uncommitted layout reported a census or a marker",
            );
        }
        ensure(
            self.width != 0 && self.external_ranges > 0 && self.marker_bytes == MARKER_BYTES,
            "a committed layout has no grouped width or no 64 byte marker",
        )?;
        ensure(
            self.external_ranges.checked_mul(REFERENCE_BYTES) == Some(self.reference_bytes),
            "the extent references are not one 76 byte record per range",
        )?;
        let files = u128::from(self.files);
        let groups = u128::from(self.extents);
        let coded = u128::from(self.coded_bytes);
        let raw = u128::from(self.external_bytes);
        ensure(
            self.extents <= self.external_ranges
                && self.extents >= self.external_ranges.div_ceil(self.width)
                && (4 * groups..=u128::from(FILES_PER_EXTENT) * groups).contains(&files)
                && self.coded_bytes.is_multiple_of(4)
                && (2 * raw..=2 * (raw + u128::from(self.external_ranges))).contains(&coded),
            "the extent census disagrees with the width or the range count",
        )
    }

    /// Every prefix this fixture routes.
    pub(crate) fn bound(&self, store: [u8; 16], head: u64, ranges: u64) -> Result<(), GoalError> {
        ensure(
            self.store_id == store,
            "the extent layout names another store",
        )?;
        ensure(
            self.head == head && self.external_through == ranges && self.external_ranges == ranges,
            "the extent layout names another routed prefix",
        )
    }

    /// A portable copy of a grouped store: same identity, no external prefix
    /// and therefore no durable width.
    pub(crate) fn portable(store: [u8; 16]) -> Self {
        Self {
            store_id: store,
            head: crate::check_store::placement::RANGES,
            external_through: 0,
            external_ranges: 0,
            external_bytes: 0,
            width: 0,
            durable: false,
            extents: 0,
            files: 0,
            coded_bytes: 0,
            marker_bytes: 0,
            reference_bytes: 0,
        }
    }
}

/// One flat `code_workers` reply, cumulative since the bind.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Workers {
    pub store_id: [u8; 16],
    pub head: u64,
    pub transfers: u64,
    pub max_transfer_ranges: u64,
    pub max_transfer_bytes: u64,
    pub scrub_batch: u64,
    pub scrub_lanes: u64,
    pub turns: u64,
    pub units: u64,
    pub max_batch_units: u64,
    pub max_live_lanes: u64,
    pub max_batch_bytes: u64,
    pub scrub_us: u64,
    pub max_scrub_us: u64,
}

impl Workers {
    pub(crate) fn parse(value: serde_json::Value) -> Result<Self, GoalError> {
        fields(&value, WORKER_FIELDS, "code_workers")?;
        let workers: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("the worker billing shape is wrong: {error}")))?;
        workers.check()?;
        Ok(workers)
    }

    pub(crate) fn check(&self) -> Result<(), GoalError> {
        ensure(
            self.max_transfer_ranges <= self.head
                && self.max_transfer_ranges <= MAX_WIDTH
                && self.max_transfer_bytes <= self.max_transfer_ranges * OBJECT_MAX,
            "a transfer exceeded the head, the width or the object bound",
        )?;
        if self.transfers == 0 {
            ensure(
                self.max_transfer_ranges == 0 && self.max_transfer_bytes == 0,
                "a binding without a transfer reported a largest one",
            )?;
        } else {
            ensure(
                self.max_transfer_ranges >= 1
                    && self.max_transfer_bytes >= self.max_transfer_ranges,
                "an installed transfer is empty or has no range",
            )?;
        }
        if self.scrub_batch == 0 && self.scrub_lanes == 0 {
            return ensure(
                self.turns == 0
                    && self.units == 0
                    && self.max_batch_units == 0
                    && self.max_live_lanes == 0
                    && self.max_batch_bytes == 0
                    && self.scrub_us == 0
                    && self.max_scrub_us == 0,
                "a disabled scrub billed a turn, a unit or a lane",
            );
        }
        ensure(
            batch(self.scrub_batch) && lanes(self.scrub_batch, self.scrub_lanes),
            "the billed scrub batch or lanes are out of range",
        )?;
        if self.turns == 0 {
            return ensure(
                self.units == 0
                    && self.max_batch_units == 0
                    && self.max_live_lanes == 0
                    && self.max_batch_bytes == 0
                    && self.scrub_us == 0
                    && self.max_scrub_us == 0,
                "a scrub without a turn billed work",
            );
        }
        ensure(
            self.units >= self.turns
                && self.units <= self.turns.saturating_mul(self.max_batch_units)
                && self.max_batch_units >= 1
                && self.max_batch_units <= self.units.min(self.scrub_batch)
                && self.max_live_lanes == self.max_batch_units.min(self.scrub_lanes)
                && self.max_batch_bytes >= self.max_batch_units
                && self.max_batch_bytes <= self.max_batch_units.saturating_mul(OBJECT_MAX)
                && self.max_scrub_us <= self.scrub_us
                && self.scrub_us <= self.turns.saturating_mul(self.max_scrub_us),
            "the scrub turns, units or lanes disagree with their own bounds",
        )
    }

    pub(crate) fn bound(&self, store: [u8; 16], head: u64) -> Result<(), GoalError> {
        ensure(
            self.store_id == store,
            "the worker billing names another store",
        )?;
        ensure(self.head == head, "the worker billing names another head")
    }

    /// A bind that requested no scrub at all.
    pub(crate) fn quiet(&self) -> bool {
        self.scrub_batch == 0
            && self.scrub_lanes == 0
            && self.turns == 0
            && self.units == 0
            && self.max_batch_units == 0
            && self.max_live_lanes == 0
            && self.max_batch_bytes == 0
            && self.scrub_us == 0
            && self.max_scrub_us == 0
    }

    /// A bind that installed no transfer and requested no scrub.
    pub(crate) fn idle(&self) -> bool {
        self.transfers == 0 && self.quiet()
    }
}

fn fields(value: &serde_json::Value, count: usize, label: &str) -> Result<(), GoalError> {
    let fields = value
        .as_object()
        .ok_or_else(|| invalid(&format!("the {label} reply is not an object")))?
        .len();
    if fields != count {
        return Err(invalid(&format!(
            "the {label} reply does not carry the {count} documented fields"
        )));
    }
    Ok(())
}
