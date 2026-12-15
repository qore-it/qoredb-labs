//! Bounded observation of the opt-in compact frame codec, independent of the
//! engine. The strict default keeps the original representation.
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

pub(crate) const ROWS: usize = 3;
pub(crate) const HOT_ROWS: u64 = 0;
pub(crate) const HEAD: u64 = 12;
pub(crate) const BATCHES: u64 = HEAD / ROWS as u64;
// 12 timed puts, nine predecessors, 111 request, 120 entity and 243 payload bytes.
pub(crate) const OUTPUT_BYTES: u64 = HEAD * (76 + 8) + 9 * 10 + 111 + 120 + 243;
pub(crate) const REPLAY_CHECKS: u64 = 27;

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent compact frame evidence: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

/// One flat `compaction` reply. Counters are since bind and only enabled.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Status {
    pub store_id: [u8; 16],
    pub head: u64,
    pub through: u64,
    pub enabled: bool,
    pub compact_layout: bool,
    pub batches: u64,
    pub transactions: u64,
    pub compacted: u64,
    pub preserved: u64,
    pub input_bytes: u64,
    pub output_bytes: u64,
    pub saved_bytes: u64,
}

impl Status {
    pub(crate) fn parse(value: serde_json::Value) -> Result<Self, GoalError> {
        if value.as_object().is_none_or(|fields| fields.len() != 12) {
            return Err(invalid(
                "compaction reply does not carry the 12 documented fields",
            ));
        }
        let status: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("compaction reply shape is wrong: {error}")))?;
        status.check()?;
        Ok(status)
    }

    fn check(&self) -> Result<(), GoalError> {
        ensure(
            self.through <= self.head
                && self.compacted.checked_add(self.preserved) == Some(self.transactions),
            "the compacted prefix or frame classification disagrees",
        )?;
        if self.batches == 0 {
            return ensure(
                self.transactions == 0
                    && self.compacted == 0
                    && self.preserved == 0
                    && self.input_bytes == 0
                    && self.output_bytes == 0
                    && self.saved_bytes == 0,
                "counters exist without a batch",
            );
        }
        ensure(
            self.enabled
                && self.batches <= self.transactions
                && self.transactions <= self.through
                && (self.compacted == 0 || self.compact_layout)
                && self.input_bytes >= self.output_bytes
                && self.output_bytes > 0
                && self.input_bytes - self.output_bytes == self.saved_bytes
                && self.saved_bytes >= self.compacted
                && (self.saved_bytes > 0) == (self.compacted > 0),
            "batch input, output and saved bytes disagree",
        )
    }
}

/// One flat `compaction` reply plus the control, replay and restart facts.
/// Counters are since bind and only enabled; the layout is persisted.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    pub rows: usize,
    pub hot_rows: u64,
    pub head: u64,
    pub through: u64,
    pub control_stored: u64,
    pub control_moved: u64,
    pub control_decoded: u64,
    pub enabled: bool,
    pub layout: bool,
    pub batches: u64,
    pub transactions: u64,
    pub compacted: u64,
    pub preserved: u64,
    pub input_bytes: u64,
    pub output_bytes: u64,
    pub saved_bytes: u64,
    pub stored: u64,
    pub moved_bytes: u64,
    pub decoded_bytes: u64,
    pub replay_checks: u64,
    pub replay_matches: u64,
    pub restored_head: u64,
    pub restored_stored: u64,
    pub restored_layout: bool,
    pub reopened_batches: u64,
    pub reopened_compacted: u64,
    pub reopened_stored: u64,
    pub disabled_stored: u64,
    pub disabled_layout: bool,
    pub refusals: u64,
}

pub(crate) fn validate(passed: bool, observation: Option<Observation>) -> Result<(), GoalError> {
    let Some(o) = observation else {
        return ensure(!passed, "the compact audit passed without its observation");
    };
    ensure(
        passed
            && o.rows == ROWS
            && o.hot_rows == HOT_ROWS
            && o.head == HEAD
            && o.through == HEAD
            && o.enabled
            && o.layout,
        "the compact prefix, opt-in or persisted layout disagrees",
    )?;
    ensure(
        o.batches == BATCHES
            && o.transactions == o.through
            && o.compacted == HEAD
            && o.preserved == 0,
        "the batch did not cover every sealed transaction once",
    )?;
    ensure(
        o.input_bytes > o.output_bytes
            && o.output_bytes == OUTPUT_BYTES
            && o.saved_bytes == o.input_bytes - o.output_bytes
            && o.stored == o.output_bytes
            && o.control_stored == o.input_bytes,
        "input, output and saved bytes do not account for the whole prefix",
    )?;
    ensure(
        o.control_moved == o.control_stored
            && o.moved_bytes == o.output_bytes
            && o.decoded_bytes == o.control_decoded
            && o.control_decoded < HEAD * 1024
            && o.control_decoded.checked_add(41 * HEAD) == Some(o.input_bytes),
        "sealed movement did not report the compact bodies or decoded bytes changed",
    )?;
    ensure(
        o.replay_checks == REPLAY_CHECKS && o.replay_matches == o.replay_checks,
        "the compacted answers did not match replay",
    )?;
    ensure(
        o.restored_head == HEAD
            && o.restored_stored == o.stored
            && o.restored_layout
            && o.reopened_batches == 0
            && o.reopened_compacted == 0
            && o.reopened_stored == o.stored,
        "the restored or rebound layout lost its compact representation",
    )?;
    ensure(
        o.disabled_stored == o.stored && o.disabled_layout && o.refusals == 1,
        "the strict default changed the layout or an invalid binding was accepted",
    )
}

pub(crate) fn validate_recorded(
    passed: impl Fn(&str) -> bool,
    observation: Option<Observation>,
) -> Result<(), GoalError> {
    validate(passed("compact.audit"), observation)?;
    ensure(
        observation.is_none()
            || super::runner::service::COMPACT_CHECKS
                .iter()
                .all(|id| passed(id)),
        "compact evidence disagrees with its checks",
    )
}

#[cfg(test)]
pub(crate) fn fixture() -> Observation {
    Observation {
        rows: ROWS,
        hot_rows: HOT_ROWS,
        head: HEAD,
        through: HEAD,
        control_stored: 4_293,
        control_moved: 4_293,
        control_decoded: 3_801,
        enabled: true,
        layout: true,
        batches: BATCHES,
        transactions: HEAD,
        compacted: HEAD,
        preserved: 0,
        input_bytes: 4_293,
        output_bytes: OUTPUT_BYTES,
        saved_bytes: 4_293 - OUTPUT_BYTES,
        stored: OUTPUT_BYTES,
        moved_bytes: OUTPUT_BYTES,
        decoded_bytes: 3_801,
        replay_checks: REPLAY_CHECKS,
        replay_matches: REPLAY_CHECKS,
        restored_head: HEAD,
        restored_stored: OUTPUT_BYTES,
        restored_layout: true,
        reopened_batches: 0,
        reopened_compacted: 0,
        reopened_stored: OUTPUT_BYTES,
        disabled_stored: OUTPUT_BYTES,
        disabled_layout: true,
        refusals: 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_recorded_shape_passes_and_each_charge_is_checked() {
        validate(true, Some(fixture())).expect("valid observation");
        assert!(validate(true, None).is_err());
        validate(false, None).expect("a failed run needs no evidence");
        let base = fixture();
        let mut cases: Vec<Observation> = Vec::new();
        let mut edit = |change: &dyn Fn(&mut Observation)| {
            let mut value = base;
            change(&mut value);
            cases.push(value);
        };
        edit(&|o| o.head += 1);
        edit(&|o| o.through -= 1);
        edit(&|o| o.enabled = false);
        edit(&|o| o.layout = false);
        edit(&|o| o.batches = 0);
        edit(&|o| o.batches = HEAD);
        edit(&|o| {
            o.compacted -= 1;
            o.preserved += 1;
        });
        edit(&|o| o.transactions -= 1);
        edit(&|o| o.compacted = 0);
        edit(&|o| o.preserved += 1);
        edit(&|o| o.input_bytes += 1);
        edit(&|o| o.output_bytes += 1);
        edit(&|o| o.saved_bytes -= 1);
        edit(&|o| o.stored += 1);
        edit(&|o| o.control_stored -= 1);
        edit(&|o| o.control_moved -= 1);
        edit(&|o| o.moved_bytes -= 1);
        edit(&|o| o.decoded_bytes -= 1);
        edit(&|o| o.control_decoded = 0);
        edit(&|o| o.replay_matches -= 1);
        edit(&|o| o.restored_layout = false);
        edit(&|o| o.reopened_batches = 1);
        edit(&|o| o.reopened_compacted = 1);
        edit(&|o| o.disabled_stored += 1);
        edit(&|o| o.disabled_layout = false);
        edit(&|o| o.refusals = 0);
        edit(&|o| {
            o.decoded_bytes = u64::MAX;
            o.control_decoded = u64::MAX;
        });
        assert!(validate_recorded(|id| id != "compact.control", Some(base)).is_err());
        for (index, case) in cases.iter().enumerate() {
            assert!(
                validate(true, Some(*case)).is_err(),
                "forgery {index} was accepted"
            );
        }
    }
}
