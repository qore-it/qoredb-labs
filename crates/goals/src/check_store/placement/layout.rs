//! The thirteen documented `code_placement` fields and their own invariants.
use super::MARKER_BYTES;
use super::model::{BUCKETS, MEMBERS};
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

/// The three placement policies a coded binding may report.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Policy {
    /// The existing control: roles rotate and slots follow the whole digest.
    Digest,
    /// The fixed eight-row cycle on the zero-based range ordinal.
    Cycle,
    /// Online list scheduling by accumulated half-shard bytes.
    Balanced,
}

impl Policy {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Digest => "digest",
            Self::Cycle => "cycle",
            Self::Balanced => "balanced",
        }
    }

    /// Only a non-digest policy owns a durable marker.
    pub(crate) fn marker(self) -> bool {
        self != Self::Digest
    }
}

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent coded placement: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

/// The exact thirteen fields every `code_placement` reply carries.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reported {
    pub store_id: [u8; 16],
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub enabled: bool,
    pub mode: Policy,
    pub durable: bool,
    pub marker_bytes: u64,
    pub odd_ranges: u64,
    pub bucket_bytes: [u64; BUCKETS],
    pub slot_bytes: [u64; MEMBERS],
    pub peak_link_bytes: u64,
}

impl Reported {
    pub(crate) fn parse(value: serde_json::Value) -> Result<Self, GoalError> {
        let fields = value
            .as_object()
            .ok_or_else(|| invalid("the reply is not an object"))?
            .len();
        if fields != 13 {
            return Err(invalid("the reply does not carry the 13 documented fields"));
        }
        let reported: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("the reply shape is wrong: {error}")))?;
        reported.check()?;
        Ok(reported)
    }

    pub(crate) fn check(&self) -> Result<(), GoalError> {
        ensure(
            self.external_through <= self.head
                && self.external_ranges <= self.external_through
                && self.external_through.div_ceil(256) <= self.external_ranges
                && (self.external_through == 0) == (self.external_bytes == 0),
            "the external prefix exceeds the head or its range count",
        )?;
        let marker = u64::from(self.durable) * MARKER_BYTES;
        ensure(
            self.marker_bytes == marker
                && (!self.mode.marker() || self.enabled)
                && self.durable == (self.mode.marker() && self.external_ranges != 0),
            "the durable marker disagrees with the policy or its bytes",
        )?;
        if !self.durable {
            return ensure(
                self.odd_ranges == 0
                    && self.bucket_bytes == [0; BUCKETS]
                    && self.slot_bytes == [0; MEMBERS]
                    && self.peak_link_bytes == 0,
                "placement loads without a durable marker",
            );
        }
        let odd = u128::from(self.external_bytes) + u128::from(self.odd_ranges);
        ensure(
            odd.is_multiple_of(2) && self.odd_ranges <= self.external_ranges,
            "the odd-length count cannot belong to these object bytes",
        )?;
        ensure(
            self.bucket_bytes.into_iter().map(u128::from).sum::<u128>() == odd / 2,
            "bucket totals disagree with the routed half-shares",
        )?;
        let mut slots = [0u128; MEMBERS];
        let mut links = [[0u128; MEMBERS]; MEMBERS];
        for (row, n) in self.bucket_bytes.into_iter().enumerate() {
            ensure(
                (n > 0) == ((row as u64) < self.external_ranges),
                "inconsistent occupied buckets",
            )?;
            let assigned = super::model::slots_of(Some(row as u8), &[0; 32]);
            for x in assigned {
                slots[x as usize] += u128::from(n);
                for y in assigned {
                    if x != y {
                        links[x as usize][y as usize] += u128::from(n);
                    }
                }
            }
        }
        ensure(
            slots == self.slot_bytes.map(u128::from)
                && links.into_iter().flatten().max() == Some(self.peak_link_bytes.into()),
            "slot or peak assignment disagrees with bucket totals",
        )
    }

    /// The reply must name the store the checks opened.
    pub(crate) fn bound(&self, store: [u8; 16]) -> Result<(), GoalError> {
        ensure(
            self.store_id == store,
            "the placement status names another store",
        )
    }
}
