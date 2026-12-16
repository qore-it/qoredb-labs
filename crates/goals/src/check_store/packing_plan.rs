//! Bounded observation of the one-hop packing plan: the size-only choice and
//! the choice weighted by the most recent successful main point hits.
use crate::bench_server::protocol::{FRAME_PACKING_ADAPTIVE, FRAME_PACKING_PLANNED};
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

use super::packing::ENVELOPE;
pub(crate) mod model;

/// One sealed range of three near copies of one key.
pub(crate) const ROWS: usize = 3;
pub(crate) const HOT_ROWS: u64 = 3;
pub(crate) const HEAD: u64 = 6;
pub(crate) const THROUGH: u64 = 3;
pub(crate) const RANGES: u64 = 1;
pub(crate) const WIDTH: u64 = ROWS as u64;
/// The adaptive window and the middle-version hits before the trigger.
pub(crate) const CAPACITY: u64 = 4096;
pub(crate) const HITS: u64 = 16;
/// Both predecessor links of one chain are legal reference candidates.
pub(crate) const CANDIDATES: u64 = 2;
/// The plan's charge for one extra parent read and one more proof record.
pub(crate) const OVERHEAD: u64 = 116;
pub(crate) const POSITION_BYTES: u64 = 36;
/// Three post-plan point answers prove the middle and last representations.
pub(crate) const ANSWERS: u64 = 3;
/// Six independent audits: compact, independent, temporal, planned, adaptive, cold.
pub(crate) const AUDITS: u64 = 6;
/// Planned without compact frames and adaptive without partition rows.
pub(crate) const REFUSALS: u64 = 2;

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent packing plan: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

/// The five policies the transport accepts; only the last two plan.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    Off,
    Independent,
    Temporal,
    Planned,
    Adaptive,
}

impl Mode {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Independent => "independent",
            Self::Temporal => "temporal",
            Self::Planned => FRAME_PACKING_PLANNED,
            Self::Adaptive => FRAME_PACKING_ADAPTIVE,
        }
    }

    fn plans(self) -> bool {
        matches!(self, Self::Planned | Self::Adaptive)
    }
}

/// The window is live. Installed charges only change after sealing.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Plan {
    pub store_id: [u8; 16],
    pub head: u64,
    pub through: u64,
    pub mode: Mode,
    pub capacity: u64,
    pub observations: u64,
    pub resident: u64,
    pub evicted: u64,
    pub batches: u64,
    pub transactions: u64,
    pub candidates: u64,
    pub selected: u64,
    pub candidate_reads: u64,
    pub selected_reads: u64,
    pub independent_bytes: u64,
    pub output_bytes: u64,
    pub saved_bytes: u64,
    pub greedy_saved_bytes: u64,
    pub optimal_saved_bytes: u64,
    pub read_cost_bytes: u64,
    pub penalty_units: u64,
    pub score_units: u64,
}

impl Plan {
    pub(crate) fn parse(value: serde_json::Value) -> Result<Self, GoalError> {
        if value.as_object().is_none_or(|fields| fields.len() != 22) {
            return Err(invalid("the reply does not carry the 22 documented fields"));
        }
        let plan: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("the reply shape is wrong: {error}")))?;
        plan.check()?;
        Ok(plan)
    }

    pub(crate) fn check(&self) -> Result<(), GoalError> {
        ensure(
            self.through <= self.head
                && self.batches <= self.transactions
                && self.transactions <= self.through
                && self.transactions.div_ceil(256) <= self.batches,
            "the packed prefix or batch count is out of range",
        )?;
        ensure(
            self.resident == self.observations.min(self.capacity)
                && self.evicted == self.observations - self.resident
                && (self.mode == Mode::Adaptive || self.observations == 0),
            "the hit window does not account for its observations",
        )?;
        ensure(
            self.capacity
                == if self.mode == Mode::Adaptive {
                    CAPACITY
                } else {
                    0
                },
            "the plan reports another adaptive capacity",
        )?;
        ensure(
            (self.mode.plans() || self.transactions == 0)
                && self.candidates <= self.transactions - self.batches
                && self.selected <= self.transactions / 2
                && self.selected <= self.candidates
                && self.candidate_reads <= self.observations
                && self.selected_reads <= self.candidate_reads
                && (self.candidates > 0 || self.candidate_reads == 0)
                && (self.selected_reads > 0 || self.read_cost_bytes == 0)
                && (self.read_cost_bytes > 0) == (self.penalty_units > 0)
                && (self.transactions > 0 || self.independent_bytes == 0)
                && self.independent_bytes >= self.output_bytes
                && self.output_bytes / ENVELOPE >= self.transactions,
            "the planned byte totals are out of range",
        )?;
        let saved = self
            .independent_bytes
            .checked_sub(self.output_bytes)
            .ok_or_else(|| invalid("the planned output exceeds its independent bytes"))?;
        ensure(
            saved == self.saved_bytes,
            "the saving disagrees with the totals",
        )?;
        ensure(
            (self.selected == 0) == (self.candidates == 0)
                && (self.candidates != 0 || (saved == 0 && self.optimal_saved_bytes == 0))
                && self.selected <= saved / 64
                && (self.candidates == 0 || self.greedy_saved_bytes >= 64)
                && (self.candidate_reads > 0 || self.optimal_saved_bytes == saved)
                && self.optimal_saved_bytes <= self.independent_bytes
                && self.optimal_saved_bytes >= saved
                && self.optimal_saved_bytes >= self.greedy_saved_bytes
                && u128::from(self.optimal_saved_bytes) * 7 + u128::from(self.penalty_units)
                    <= u128::from(saved) * 8,
            "the plan keeps less than seven eighths of the optimal saving",
        )?;
        ensure(
            self.penalty_units <= self.saved_bytes
                && self.penalty_units <= self.read_cost_bytes
                && self.score_units
                    == self
                        .saved_bytes
                        .checked_mul(8)
                        .and_then(|n| n.checked_sub(self.penalty_units))
                        .ok_or_else(|| invalid("the score overflowed"))?,
            "the demand penalty or score disagrees with the plan",
        )
    }

    /// Reopen a packed store without the planning policy.
    pub(crate) fn disabled(&self) -> Result<(), GoalError> {
        self.check()?;
        ensure(
            self.mode == Mode::Off
                && self.head == HEAD
                && self.through == THROUGH
                && self.transactions == 0,
            "disabled rebind reported work or lost the sealed prefix",
        )
    }
}

/// One flat plan reply plus the matched representation lengths, the hot and
/// cold decisions and the post-plan point spans.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    pub rows: usize,
    pub hot_rows: u64,
    pub head: u64,
    pub through: u64,
    pub ranges: u64,
    /// Compact-only control before independent compression.
    pub compact_stored: u64,
    pub compact_lengths: [u64; ROWS],
    /// The independent Zstandard control over the same dense frames.
    pub dense_stored: u64,
    pub dense_lengths: [u64; ROWS],
    pub temporal_stored: u64,
    pub temporal_lengths: [u64; ROWS],
    pub planned: Plan,
    pub planned_lengths: [u64; ROWS],
    pub adaptive: Plan,
    pub adaptive_lengths: [u64; ROWS],
    pub cold: Plan,
    pub cold_lengths: [u64; ROWS],
    pub late: Plan,
    pub first_gain: u64,
    pub last_gain: u64,
    pub planned_middle_spans: u64,
    pub adaptive_middle_spans: u64,
    pub adaptive_last_spans: u64,
    pub answers: u64,
    pub recovered: Plan,
    pub recovered_layout: bool,
    pub disabled: Plan,
    pub audits: u64,
    pub refusals: u64,
}

fn sum(lengths: &[u64; ROWS]) -> Result<u64, GoalError> {
    lengths
        .iter()
        .try_fold(0u64, |total, length| total.checked_add(*length))
        .ok_or_else(|| invalid("the stored length total overflowed"))
}

fn extra(parent: u64, gain: u64) -> u128 {
    (u128::from(parent) + u128::from(OVERHEAD + POSITION_BYTES * WIDTH)).saturating_sub(gain.into())
}

fn expected_plan(
    plan: &Plan,
    mode: Mode,
    lengths: [u64; ROWS],
    observation: &Observation,
) -> Result<u64, GoalError> {
    ensure(
        plan.mode == mode && plan.store_id == observation.planned.store_id,
        "the plan echoes another mode or store",
    )?;
    ensure(
        plan.head == HEAD
            && plan.through == THROUGH
            && plan.batches == RANGES
            && plan.transactions == THROUGH
            && plan.candidates == CANDIDATES
            && plan.selected == 1
            && plan.selected_reads == 0,
        "the plan does not describe the one sealed range",
    )?;
    ensure(
        plan.independent_bytes == observation.dense_stored
            && plan.output_bytes == sum(&lengths)?
            && plan.optimal_saved_bytes == observation.first_gain
            && plan.greedy_saved_bytes == observation.first_gain,
        "the planned totals disagree with the measured representations",
    )?;
    Ok(plan.saved_bytes)
}

fn validate_decision(o: &Observation) -> Result<(), GoalError> {
    let expected = model::lengths(o.planned.store_id)?;
    ensure(
        o.compact_lengths == expected.compact
            && o.dense_lengths == expected.dense
            && [o.temporal_lengths[1], o.adaptive_lengths[2]] == expected.delta,
        "lengths disagree with the reconstructed controls or candidate records",
    )?;
    ensure(
        o.compact_stored == sum(&o.compact_lengths)?
            && o.dense_stored == sum(&o.dense_lengths)?
            && o.temporal_stored == sum(&o.temporal_lengths)?
            && o.planned_lengths[1] == o.temporal_lengths[1],
        "the measured representation totals or delta lengths disagree",
    )?;
    ensure(
        o.compact_stored > o.dense_stored
            && o.dense_stored > o.temporal_stored
            && o.temporal_stored > 0,
        "the measured representations do not shrink",
    )?;
    ensure(
        o.temporal_lengths[0] == o.dense_lengths[0]
            && o.temporal_lengths[2] == o.dense_lengths[2]
            && o.temporal_lengths[1] < o.dense_lengths[1],
        "the first reference did not replace the second version",
    )?;
    let first = o.dense_lengths[1]
        .checked_sub(o.planned_lengths[1])
        .ok_or_else(|| invalid("the first reference expanded its child"))?;
    let last = o.dense_lengths[2]
        .checked_sub(o.adaptive_lengths[2])
        .ok_or_else(|| invalid("the last reference expanded its child"))?;
    ensure(
        first == o.first_gain
            && last == o.last_gain
            && first > last
            && first >= 64.max(o.dense_lengths[1].div_ceil(8))
            && last >= 64.max(o.dense_lengths[2].div_ceil(8)),
        "a candidate gain or its eligibility disagrees with the measured lengths",
    )?;
    ensure(
        o.planned_lengths[0] == o.dense_lengths[0]
            && o.planned_lengths[2] == o.dense_lengths[2]
            && o.adaptive_lengths[0] == o.dense_lengths[0]
            && o.adaptive_lengths[1] == o.dense_lengths[1]
            && o.adaptive_lengths[2] < o.dense_lengths[2],
        "a plan changed a frame it must keep independent",
    )?;
    ensure(
        o.cold_lengths == o.planned_lengths && o.cold.saved_bytes == o.first_gain,
        "the size-only and cold decisions did not keep the first link",
    )?;
    let hot_weight = 8u128 * first as u128
        - (HITS as u128 * extra(o.dense_lengths[0], first)).min(first as u128);
    let cold_weight = 8u128 * last as u128;
    ensure(
        cold_weight > hot_weight && cold_weight >= 7 * first as u128,
        "the hot middle did not outweigh the larger saving or broke the cap",
    )?;
    Ok(())
}

pub(crate) fn validate(passed: bool, observation: Option<Observation>) -> Result<(), GoalError> {
    let Some(o) = observation else {
        return ensure(!passed, "the plan audit passed without its observation");
    };
    ensure(
        passed
            && o.rows == ROWS
            && o.hot_rows == HOT_ROWS
            && o.head == HEAD
            && o.through == THROUGH
            && o.ranges == RANGES
            && o.answers == ANSWERS
            && o.audits == AUDITS
            && o.refusals == REFUSALS,
        "the plan fixture, answer or refusal counts disagree",
    )?;
    o.planned.check()?;
    o.adaptive.check()?;
    o.cold.check()?;
    o.late.check()?;
    o.recovered.check()?;
    o.disabled.disabled()?;
    validate_decision(&o)?;
    let planned = expected_plan(&o.planned, Mode::Planned, o.planned_lengths, &o)?;
    let adaptive = expected_plan(&o.adaptive, Mode::Adaptive, o.adaptive_lengths, &o)?;
    let cold = expected_plan(&o.cold, Mode::Adaptive, o.cold_lengths, &o)?;
    ensure(
        planned == o.first_gain
            && cold == o.first_gain
            && adaptive == o.last_gain
            && o.planned.capacity == 0
            && o.planned.observations == 0
            && o.cold.capacity == CAPACITY
            && o.cold.observations == 0
            && o.adaptive.capacity == CAPACITY
            && o.adaptive.observations == HITS
            && o.planned.candidate_reads == 0
            && o.cold.candidate_reads == 0
            && o.adaptive.candidate_reads == HITS
            && o.planned.selected_reads == 0
            && o.adaptive.selected_reads == 0,
        "the plan counter snapshot disagrees with the fixture demand",
    )?;
    ensure(
        o.adaptive.selected == 1
            && o.adaptive.penalty_units == 0
            && o.adaptive.read_cost_bytes == 0
            && o.adaptive.score_units == o.last_gain * 8
            && o.planned.selected == 1
            && o.planned.score_units == o.first_gain * 8,
        "the selected edge, charge or score disagrees with the plan",
    )?;
    ensure(
        o.late
            == Plan {
                observations: HITS + ANSWERS + 2,
                resident: HITS + ANSWERS + 2,
                ..o.adaptive
            }
            && o.recovered.mode == Mode::Planned
            && o.recovered.store_id == o.planned.store_id
            && o.disabled.store_id == o.planned.store_id
            && o.recovered.head == HEAD
            && o.recovered.transactions == 0
            && o.recovered.through == THROUGH
            && o.recovered.selected == 0
            && o.recovered.independent_bytes == 0
            && o.recovered.output_bytes == 0
            && o.recovered.saved_bytes == 0
            && o.recovered_layout,
        "late demand or a rebind changed a sealed decision",
    )?;
    ensure(
        o.planned_middle_spans == 2 && o.adaptive_middle_spans == 1 && o.adaptive_last_spans == 2,
        "the point spans do not protect the hot middle instead of the last",
    )
}

pub(crate) fn validate_recorded(
    passed: impl Fn(&str) -> bool,
    observation: Option<Observation>,
) -> Result<(), GoalError> {
    let audit = passed("packing.plan_audit");
    let Some(observation) = observation else {
        return ensure(
            !audit,
            "the plan audit passed without its recorded observation",
        );
    };
    validate(true, Some(observation))?;
    ensure(
        audit
            && super::runner::service::PACKING_PLAN_CHECKS
                .iter()
                .all(|id| passed(id)),
        "packing-plan evidence disagrees with its checks",
    )
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod fixture;
#[cfg(test)]
pub(crate) use fixture::fixture;
