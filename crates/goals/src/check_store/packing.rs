//! Bounded observation of the opt-in sealed-frame packing policy: independent
//! Zstandard bodies (codec 3) and one anchored dictionary record (codec 4).
//! The strict default keeps the compact or original frame untouched.
use crate::bench_server::protocol::{FRAME_PACKING_OFF, frame_packing_mode};
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

/// Seal width: two versions of each of the three keys per range.
pub(crate) const ROWS: usize = 6;
pub(crate) const HEAD: u64 = 12;
pub(crate) const RANGES: u64 = HEAD / ROWS as u64;
/// Frames stored by the compact-only control and by the independent copy.
pub(crate) const INDEPENDENT_FRAMES: u64 = HEAD;
/// In the temporal copy the first put of each key stays independent.
pub(crate) const TEMPORAL_FRAMES: u64 = HEAD / 2;
/// The second version of each key is one anchored record.
pub(crate) const TEMPORAL_RECORDS: u64 = HEAD / 2;
/// Every frame in this fixture has a strictly better representation.
pub(crate) const UNCHANGED: u64 = 0;
/// Replayed probes the control, independent and temporal copies must agree on.
pub(crate) const ANSWERS: u64 = 25;
/// Three refused command lines: no compact flag, no partition rows, a bad mode.
pub(crate) const REFUSALS: u64 = 3;
/// The temporal rule's canonical bounds.
pub(crate) const LIMIT: u64 = 32 * 1024;
/// Frame header and whole-frame digest around every stored body.
pub(crate) const ENVELOPE: u64 = 41;

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent sealed-frame packing: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

/// One flat `packing` reply. Counters cover this bind; positions and the
/// durable layout survive it.
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Status {
    pub store_id: [u8; 16],
    pub head: u64,
    pub through: u64,
    pub mode: String,
    pub packed_layout: bool,
    pub batches: u64,
    pub transactions: u64,
    pub independent: u64,
    pub temporal: u64,
    pub unchanged: u64,
    pub input_bytes: u64,
    pub output_bytes: u64,
    pub saved_bytes: u64,
    pub anchor_bytes: u64,
}

impl Status {
    pub(crate) fn parse(value: serde_json::Value) -> Result<Self, GoalError> {
        if value.as_object().is_none_or(|fields| fields.len() != 14) {
            return Err(invalid(
                "packing reply does not carry the 14 documented fields",
            ));
        }
        let status: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("packing reply shape is wrong: {error}")))?;
        status.check()?;
        Ok(status)
    }

    pub(crate) fn check(&self) -> Result<(), GoalError> {
        ensure(
            frame_packing_mode(&self.mode),
            "the reported frame-packing mode is unknown",
        )?;
        ensure(
            self.through <= self.head
                && self.batches <= self.transactions
                && self.transactions <= self.through
                && self.transactions.div_ceil(256) <= self.batches,
            "the packed prefix or batch count is out of range",
        )?;
        let classified = self
            .independent
            .checked_add(self.temporal)
            .and_then(|n| n.checked_add(self.unchanged))
            .ok_or_else(|| invalid("frame classification overflow"))?;
        if self.mode == FRAME_PACKING_OFF {
            return ensure(
                self.batches == 0
                    && self.transactions == 0
                    && classified == 0
                    && self.input_bytes == 0
                    && self.output_bytes == 0
                    && self.saved_bytes == 0
                    && self.anchor_bytes == 0,
                "the disabled policy reported work",
            );
        }
        ensure(
            classified == self.transactions
                && self.temporal <= self.transactions / 2
                && (matches!(self.mode.as_str(), "temporal" | "planned" | "adaptive")
                    || self.temporal == 0),
            "installed, referenced and unchanged frames do not classify the batch",
        )?;
        if self.batches == 0 {
            return ensure(
                self.transactions == 0
                    && self.input_bytes == 0
                    && self.output_bytes == 0
                    && self.saved_bytes == 0
                    && self.anchor_bytes == 0,
                "counters exist without a batch",
            );
        }
        let packed = self
            .independent
            .checked_add(self.temporal)
            .ok_or_else(|| invalid("packed record overflow"))?;
        let saved = self
            .input_bytes
            .checked_sub(self.output_bytes)
            .ok_or_else(|| invalid("stored bytes exceed their compact input"))?;
        ensure(
            packed <= self.transactions
                && (packed == 0 || self.packed_layout)
                && self
                    .transactions
                    .checked_mul(ENVELOPE)
                    .is_some_and(|n| self.output_bytes >= n)
                && saved == self.saved_bytes
                && self
                    .temporal
                    .checked_mul(64)
                    .and_then(|n| n.checked_add(self.independent))
                    .is_some_and(|n| saved >= n)
                && self.anchor_bytes <= self.output_bytes
                && (self.saved_bytes > 0) == (packed > 0)
                && (self.temporal == 0) == (self.anchor_bytes == 0),
            "input, output or saved bytes disagree with the installed records",
        )?;
        ensure(
            self.temporal
                .checked_mul(ENVELOPE)
                .is_some_and(|n| self.anchor_bytes >= n)
                && self
                    .temporal
                    .checked_mul(LIMIT.saturating_add(ENVELOPE))
                    .is_some_and(|n| self.anchor_bytes <= n),
            "referenced anchor bytes do not follow the temporal records",
        )
    }

    /// The compact-only control: no policy and no charge.
    pub(crate) fn off(&self) -> Result<(), GoalError> {
        self.check()?;
        ensure(
            self.mode == FRAME_PACKING_OFF && !self.packed_layout,
            "the strict control reported a packing policy or a packed layout",
        )
    }

    /// A live policy that installed the whole fixture exactly once.
    pub(crate) fn active(&self, mode: &str) -> Result<(), GoalError> {
        self.check()?;
        ensure(
            self.mode == mode
                && self.packed_layout
                && self.through == HEAD
                && self.batches == RANGES
                && self.transactions == HEAD
                && self.unchanged == UNCHANGED,
            "the active policy did not install the sealed fixture",
        )
    }
}

/// One flat `packing` reply plus the matched control, physical and restart
/// facts. Counters are since bind; the layout is persisted in the store.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    pub rows: usize,
    pub head: u64,
    pub through: u64,
    pub ranges: u64,
    pub control_stored: u64,
    pub control_frames: u64,
    pub independent_stored: u64,
    pub independent_input: u64,
    pub independent_output: u64,
    pub independent_frames: u64,
    pub temporal_stored: u64,
    pub temporal_input: u64,
    pub temporal_output: u64,
    pub temporal_frames: u64,
    pub temporal_records: u64,
    pub anchor_bytes: u64,
    pub anchor_stored: u64,
    pub anchor_spans: u64,
    pub dependent_read_bytes: u64,
    pub independent_lengths: [u64; 12],
    pub temporal_lengths: [u64; 12],
    pub unchanged: u64,
    pub batches: u64,
    pub answers: u64,
    pub independent_answers: u64,
    pub temporal_answers: u64,
    pub replay_checks: u64,
    pub reopened_batches: u64,
    pub reopened_records: u64,
    pub reopened_stored: u64,
    pub disabled_stored: u64,
    pub disabled_layout: bool,
    pub restored_stored: u64,
    pub restored_layout: bool,
    pub refusals: u64,
}

pub(crate) fn compact_length(index: usize) -> u64 {
    // Header, timed put, 2 KiB value, request, entity and optional predecessor.
    76 + 8 + 2048 + 9 + 10 + u64::from(index >= 9) + 10 * u64::from(index >= 3)
}

fn validate_lengths(o: &Observation) -> Result<(), GoalError> {
    let mut compact = 0;
    let mut independent = 0;
    let mut temporal = 0;
    let mut anchor = 0;
    for (i, (&single, &packed)) in o
        .independent_lengths
        .iter()
        .zip(&o.temporal_lengths)
        .enumerate()
    {
        let input = compact_length(i);
        ensure(
            (ENVELOPE + 1..input).contains(&single) && (ENVELOPE + 1..=single).contains(&packed),
            "invalid per-frame byte charge",
        )?;
        if i % ROWS < ROWS / 2 {
            ensure(single == packed, "independent anchor changed length")?;
            anchor += single;
        } else {
            ensure(
                packed > ENVELOPE + 40 && single - packed >= 64.max(single.div_ceil(8)),
                "reference did not meet the saving rule",
            )?;
        }
        compact += input;
        independent += single;
        temporal += packed;
    }
    ensure(
        o.control_stored == compact
            && o.independent_stored == independent
            && o.temporal_stored == temporal
            && o.anchor_stored == anchor
            && o.dependent_read_bytes == o.temporal_lengths[0] + o.temporal_lengths[3],
        "physical frame lengths disagree with stored, anchor or point totals",
    )
}

pub(crate) fn validate(passed: bool, observation: Option<Observation>) -> Result<(), GoalError> {
    let Some(o) = observation else {
        return ensure(!passed, "the packing audit passed without its observation");
    };
    ensure(
        passed
            && o.rows == ROWS
            && o.head == HEAD
            && o.through == HEAD
            && o.ranges == RANGES
            && o.control_frames == HEAD
            && o.independent_frames == INDEPENDENT_FRAMES
            && o.temporal_frames == TEMPORAL_FRAMES
            && o.temporal_records == TEMPORAL_RECORDS
            && o.unchanged == UNCHANGED
            && o.batches == RANGES,
        "the sealed fixture, installed representation or frame counts disagree",
    )?;
    ensure(
        o.control_stored > o.independent_stored
            && o.independent_stored > o.temporal_stored
            && o.independent_stored == o.independent_output
            && o.temporal_stored == o.temporal_output
            && o.independent_input == o.control_stored
            && o.temporal_input == o.control_stored,
        "the stored bytes do not shrink from the compact control to the anchored record",
    )?;
    ensure(
        o.anchor_bytes == o.anchor_stored
            && o.temporal_records
                .checked_mul(ENVELOPE)
                .is_some_and(|n| o.anchor_stored >= n)
            && o.temporal_records
                .checked_mul(LIMIT.saturating_add(ENVELOPE))
                .is_some_and(|n| o.anchor_stored <= n)
            && o.anchor_spans == 2,
        "the referenced anchor totals or the dependent point spans disagree",
    )?;
    ensure(
        o.answers == ANSWERS
            && o.independent_answers == o.answers
            && o.temporal_answers == o.answers
            && o.replay_checks == HEAD,
        "a copy did not serve every replayed answer or exact retry",
    )?;
    ensure(
        o.reopened_batches == 0
            && o.reopened_records == 0
            && o.reopened_stored == o.temporal_stored
            && o.disabled_stored == o.temporal_stored
            && o.disabled_layout
            && o.restored_stored == o.temporal_stored
            && o.restored_layout,
        "reopen, a disabled rebind or a portable restore lost the packed layout",
    )?;
    validate_lengths(&o)?;
    ensure(o.refusals == REFUSALS, "a malformed binding was accepted")
}

pub(crate) fn validate_recorded(
    passed: impl Fn(&str) -> bool,
    observation: Option<Observation>,
) -> Result<(), GoalError> {
    validate(passed("packing.audit"), observation)?;
    ensure(
        observation.is_none()
            || super::runner::service::PACKING_CHECKS
                .iter()
                .all(|id| passed(id)),
        "packing evidence disagrees with its checks",
    )
}

#[cfg(test)]
pub(crate) fn fixture() -> Observation {
    Observation {
        rows: ROWS,
        head: HEAD,
        through: HEAD,
        ranges: RANGES,
        control_stored: 25_905,
        control_frames: HEAD,
        independent_stored: 19_176,
        independent_input: 25_905,
        independent_output: 19_176,
        independent_frames: INDEPENDENT_FRAMES,
        temporal_stored: 13_306,
        temporal_input: 25_905,
        temporal_output: 13_306,
        temporal_frames: TEMPORAL_FRAMES,
        temporal_records: TEMPORAL_RECORDS,
        anchor_bytes: 9_584,
        anchor_stored: 9_584,
        anchor_spans: 2,
        dependent_read_bytes: 2217,
        independent_lengths: [
            1597, 1597, 1598, 1598, 1598, 1600, 1597, 1597, 1598, 1598, 1598, 1600,
        ],
        temporal_lengths: [
            1597, 1597, 1598, 620, 620, 621, 1597, 1597, 1598, 620, 620, 621,
        ],
        unchanged: 0,
        batches: RANGES,
        answers: ANSWERS,
        independent_answers: ANSWERS,
        temporal_answers: ANSWERS,
        replay_checks: HEAD,
        reopened_batches: 0,
        reopened_records: 0,
        reopened_stored: 13_306,
        disabled_stored: 13_306,
        disabled_layout: true,
        restored_stored: 13_306,
        restored_layout: true,
        refusals: REFUSALS,
    }
}

#[cfg(test)]
mod tests;
