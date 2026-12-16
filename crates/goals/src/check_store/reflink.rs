//! Independent verification of copy-on-write extent repair.
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

mod observation;
mod oracle;
mod pieces;
#[cfg(test)]
mod tests;

pub(crate) use observation::{
    Capability, Kind, Observation, Reading, Shape, validate, validate_recorded,
};
pub(crate) use oracle::{file, offline, sweep};
pub(crate) use pieces::{file_bytes, pieces};
#[cfg(test)]
pub(crate) use tests::fixture;

/// Keys in one recorded `reflink` object.
pub(crate) const FIELDS: usize = 6;
/// The grouped width the v24 probes request: the same shared fixture as v23.
pub(crate) const WIDTH: u64 = crate::check_store::extent::WIDTH;
/// The automatic scrub interval every probe requests.
pub(crate) const INTERVAL_MS: u64 = crate::check_store::extent::INTERVAL_MS;
/// The group whose replacement directory holds no file before the bind.
pub(crate) const EMPTIED: u8 = crate::check_store::extent::EMPTIED;
/// The group whose two slot directories are hidden before the bind.
pub(crate) const HELD: u8 = crate::check_store::extent::HELD;
/// Serve launches the admission probe must see refused.
pub(crate) const LAUNCH_REFUSALS: u64 = 2;
/// Offline pages the admission probe must see refused.
pub(crate) const PAGE_REFUSALS: u64 = 2;
/// Refused lines of those that are also malformed.
pub(crate) const MALFORMED: u64 = 1;
/// Points answered on the damaged and returned bindings.
pub(crate) const ANSWERS: u64 = 2 * crate::check_store::placement::RANGES;
/// Selected, inherited, plain, damaged, waiting and returned.
pub(crate) const STATUSES: u64 = 6;

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent reflink repair: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

/// One exhaustive check of a recorded six-counter `reflink` object.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reflink {
    pub cloned_files: u64,
    pub cloned_bytes: u64,
    pub patched_pieces: u64,
    pub patched_bytes: u64,
    pub fallback_files: u64,
    pub fallback_bytes: u64,
}

impl Reflink {
    pub(crate) fn parse(value: serde_json::Value) -> Result<Self, GoalError> {
        let fields = value
            .as_object()
            .ok_or_else(|| invalid("the reflink record is not an object"))?
            .len();
        if fields != FIELDS {
            return Err(invalid("the reflink record does not carry six fields"));
        }
        let record: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("the reflink record shape is wrong: {error}")))?;
        record.check()?;
        Ok(record)
    }

    /// A supported private clone of one whole file, patched at `pieces` spans.
    pub(crate) fn cloned(file_bytes: u64, pieces: u64, patched_bytes: u64) -> Self {
        Self {
            cloned_files: 1,
            cloned_bytes: file_bytes,
            patched_pieces: pieces,
            patched_bytes,
            fallback_files: 0,
            fallback_bytes: 0,
        }
    }

    /// The ordinary whole-file replacement of one file.
    pub(crate) fn whole(file_bytes: u64) -> Self {
        Self {
            fallback_files: 1,
            fallback_bytes: file_bytes,
            ..Self::default()
        }
    }

    pub(crate) fn zero(&self) -> bool {
        *self == Self::default()
    }

    /// The counters must describe complete files and patched spans inside them.
    pub(crate) fn check(&self) -> Result<(), GoalError> {
        ensure(
            (self.cloned_files == 0) == (self.cloned_bytes == 0)
                && self.cloned_bytes >= self.cloned_files
                && self.patched_bytes >= self.patched_pieces
                && (self.patched_pieces == 0) == (self.patched_bytes == 0)
                && self.patched_pieces >= self.cloned_files
                && self
                    .patched_bytes
                    .checked_add(self.cloned_files)
                    .is_some_and(|v| v <= self.cloned_bytes)
                && self.fallback_bytes >= self.fallback_files
                && (self.fallback_files == 0) == (self.fallback_bytes == 0),
            "the clone, patch and fallback counters disagree with each other",
        )?;
        self.cloned_files
            .checked_add(self.fallback_files)
            .map(|_| ())
            .ok_or_else(|| invalid("the replaced file count overflowed"))
    }

    /// The exact counters one eligible file must record for `capability`.
    pub(crate) fn expected(
        capability: Capability,
        file_bytes: u64,
        pieces: u64,
        patched_bytes: u64,
    ) -> Self {
        match capability {
            Capability::Clone => Self::cloned(file_bytes, pieces, patched_bytes),
            Capability::Fallback => Self::whole(file_bytes),
        }
    }
}
