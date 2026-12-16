//! The fourteen documented `code_placement` fields of the two mask modes: the
//! thirteen legacy keys plus one mask row, and their own invariants.
use super::{FIELDS, MARKER_BYTES, MASK_ROWS};
use crate::check_store::placement::model::{BUCKETS, GROUPS, MEMBERS};
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The two placement policies that own one group mask per sealed range.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    /// All sixteen masks chosen from the links visible at the transfer.
    Online,
    /// The first choice of a rolling nine already sealed ranges, frozen.
    Window,
}

impl Mode {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::Window => "window",
        }
    }

    /// Visible already sealed ranges at one decision.
    pub(crate) fn limit(self) -> u8 {
        match self {
            Self::Online => 1,
            Self::Window => super::WIDTH,
        }
    }

    /// One policy previews the whole rolling window before it freezes a choice.
    pub(crate) fn previews(self) -> u8 {
        match self {
            Self::Online => 0,
            Self::Window => 1,
        }
    }
}

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent code window: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

fn narrow(values: impl IntoIterator<Item = u128>) -> Result<Vec<u64>, GoalError> {
    values
        .into_iter()
        .map(|value| u64::try_from(value).map_err(|_| invalid("a placement charge overflowed")))
        .collect()
}

/// The slots of the four groups of one mask, in group order.
pub(crate) fn mask_slots(mask: u8) -> [usize; GROUPS] {
    std::array::from_fn(|group| 2 * group + usize::from((mask >> group) & 1))
}

/// The eight bucket totals of one mask row: masks `i` and `i + 8` share the
/// low three group bits and differ only in the low bit of group three.
pub(crate) fn buckets(mask_bytes: &[u64; MASK_ROWS]) -> Result<[u64; BUCKETS], GoalError> {
    let mut buckets = Vec::with_capacity(BUCKETS);
    for row in 0..BUCKETS {
        let total = u128::from(mask_bytes[row]) + u128::from(mask_bytes[row + BUCKETS]);
        buckets.push(total);
    }
    Ok(narrow(buckets)?.try_into().expect("eight bucket rows"))
}

/// The exact fourteen fields a masked `code_placement` reply carries.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Layout {
    pub store_id: [u8; 16],
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub enabled: bool,
    pub mode: Mode,
    pub durable: bool,
    pub marker_bytes: u64,
    pub odd_ranges: u64,
    pub bucket_bytes: [u64; BUCKETS],
    pub slot_bytes: [u64; MEMBERS],
    pub peak_link_bytes: u64,
    pub mask_bytes: [u64; MASK_ROWS],
}

impl Layout {
    pub(crate) fn parse(value: Value) -> Result<Self, GoalError> {
        let fields = value
            .as_object()
            .ok_or_else(|| invalid("the reply is not an object"))?
            .len();
        if fields != FIELDS {
            return Err(invalid(
                "a masked mode must carry the 14 documented fields with its mask row",
            ));
        }
        if value
            .get("mask_bytes")
            .and_then(Value::as_array)
            .map(Vec::len)
            != Some(MASK_ROWS)
        {
            return Err(invalid("the mask row must hold sixteen totals"));
        }
        let layout: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("the reply shape is wrong: {error}")))?;
        layout.check()?;
        Ok(layout)
    }

    pub(crate) fn check(&self) -> Result<(), GoalError> {
        ensure(
            self.external_through <= self.head
                && self.external_ranges <= self.external_through
                && self.external_through.div_ceil(256) <= self.external_ranges
                && (self.external_through == 0) == (self.external_bytes == 0)
                && self.enabled,
            "the external prefix exceeds the head, its range count or its binding",
        )?;
        ensure(
            self.marker_bytes == u64::from(self.durable) * MARKER_BYTES
                && self.durable == (self.external_ranges != 0),
            "the durable mask marker disagrees with the routed prefix",
        )?;
        if !self.durable {
            return ensure(
                self.odd_ranges == 0
                    && self.bucket_bytes == [0; BUCKETS]
                    && self.slot_bytes == [0; MEMBERS]
                    && self.peak_link_bytes == 0
                    && self.mask_bytes == [0; MASK_ROWS],
                "a placement charge before the first mapped transfer",
            );
        }
        let total = self
            .mask_bytes
            .into_iter()
            .map(u128::from)
            .try_fold(0u128, |sum, value| sum.checked_add(value))
            .ok_or_else(|| invalid("the mask row overflowed"))?;
        let odd = u128::from(self.external_bytes) + u128::from(self.odd_ranges);
        ensure(
            odd.is_multiple_of(2)
                && odd / 2 == total
                && self.odd_ranges <= self.external_ranges
                && self.bucket_bytes == buckets(&self.mask_bytes)?,
            "the mask row, bucket row or routed half-shares disagree",
        )?;
        ensure(
            self.slots()? == self.slot_bytes && self.peak()? > 0,
            "slot or link charges disagree with the mask row",
        )?;
        ensure(
            self.peak_link_bytes == self.peak()?,
            "the busiest link disagrees with the mask row",
        )
    }

    /// The slot totals of the mask row, derived without the engine.
    pub(crate) fn slots(&self) -> Result<[u64; MEMBERS], GoalError> {
        let mut slots = [0u128; MEMBERS];
        for (mask, total) in self.mask_bytes.iter().enumerate() {
            for slot in mask_slots(mask as u8) {
                slots[slot] = slots[slot]
                    .checked_add(u128::from(*total))
                    .ok_or_else(|| invalid("a slot charge overflowed"))?;
            }
        }
        Ok(narrow(slots)?.try_into().expect("eight slots"))
    }

    /// The load of every ordered pair of group slots: a rebuild reads one piece
    /// from a survivor in either direction, so both cells carry the pair's load.
    pub(crate) fn links(&self) -> Result<[[u64; MEMBERS]; MEMBERS], GoalError> {
        let mut links = [[0u128; MEMBERS]; MEMBERS];
        for (mask, total) in self.mask_bytes.iter().enumerate() {
            let slots = mask_slots(mask as u8);
            for (group, donor) in slots.iter().enumerate() {
                for target in slots.iter().skip(group + 1) {
                    for (from, to) in [(*donor, *target), (*target, *donor)] {
                        let cell = &mut links[from][to];
                        *cell = cell
                            .checked_add(u128::from(*total))
                            .ok_or_else(|| invalid("a repair link charge overflowed"))?;
                    }
                }
            }
        }
        let wide: Vec<u128> = links.into_iter().flatten().collect();
        let narrow = narrow(wide)?;
        Ok(std::array::from_fn(|row| {
            std::array::from_fn(|column| narrow[row * MEMBERS + column])
        }))
    }

    /// The busiest unordered group-pair link of the mask row.
    pub(crate) fn peak(&self) -> Result<u64, GoalError> {
        Ok(self.links()?.into_iter().flatten().max().unwrap_or(0))
    }

    /// The reply must name the store the checks opened.
    pub(crate) fn bound(&self, store: [u8; 16]) -> Result<(), GoalError> {
        ensure(
            self.store_id == store,
            "the code layout names another store",
        )
    }
}
