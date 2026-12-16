//! The fifteen documented `tier_proofs` fields and their invariants.
use super::{ensure, invalid};
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

/// The three verified read modes the operator may report.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Whole,
    Frame,
    Auto,
}

/// The exact fifteen fields every `tier_proofs` reply carries.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reply {
    pub store_id: [u8; 16],
    pub head: u64,
    pub through: u64,
    pub mode: Mode,
    pub shared: bool,
    pub catalog_lookups: u64,
    pub catalog_bytes: u64,
    pub cache_lookups: u64,
    pub cache_bytes: u64,
    pub frame_reads: u64,
    pub frame_bytes: u64,
    pub anchor_reads: u64,
    pub anchor_bytes: u64,
    pub reuses: u64,
    pub reused_bytes: u64,
}

impl Reply {
    pub(crate) fn parse(value: serde_json::Value) -> Result<Self, GoalError> {
        if value.as_object().is_none_or(|fields| fields.len() != 15) {
            return Err(invalid("the reply does not carry the 15 documented fields"));
        }
        let reply: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("the reply shape is wrong: {error}")))?;
        reply.check()?;
        Ok(reply)
    }

    pub(crate) fn check(&self) -> Result<(), GoalError> {
        ensure(
            self.through <= self.head,
            "the durable proof prefix exceeds the head",
        )?;
        let counted = self
            .catalog_lookups
            .checked_add(self.cache_lookups)
            .and_then(|n| n.checked_add(self.reuses))
            .ok_or_else(|| invalid("the proof lookup counters overflow"))?;
        ensure(
            counted == self.frame_reads
                && (self.frame_reads == 0) == (self.frame_bytes == 0)
                && self.frame_bytes >= self.frame_reads,
            "the frame reads disagree with their proof lookups or bytes",
        )?;
        ensure(
            self.anchor_reads <= self.frame_reads / 2
                && (self.anchor_reads == 0) == (self.anchor_bytes == 0)
                && self.anchor_bytes <= self.frame_bytes
                && (self.reuses == 0) == (self.reused_bytes == 0)
                && u128::from(self.reused_bytes)
                    <= u128::from(self.catalog_bytes) + u128::from(self.cache_bytes)
                && self.reuses <= self.anchor_reads,
            "the anchor or reuse counters are malformed",
        )?;
        let valid = |count: u64, bytes: u64| {
            let n = u128::from(count);
            let b = u128::from(bytes);
            (n * 152..=n * 9332).contains(&b) && (b - n * 116).is_multiple_of(36)
        };
        ensure(
            valid(self.catalog_lookups, self.catalog_bytes)
                && valid(self.cache_lookups, self.cache_bytes)
                && valid(self.reuses, self.reused_bytes)
                && (self.catalog_lookups == 0 || self.through > 0),
            "the proof record counters are malformed",
        )?;
        ensure(
            self.cache_lookups == 0 || self.mode == Mode::Auto,
            "only auto reads report transient cache hits",
        )?;
        if self.shared {
            ensure(
                self.mode != Mode::Whole && self.reuses == self.anchor_reads,
                "shared proofs did not reuse every anchor read",
            )?;
        } else {
            ensure(
                self.reuses == 0 && self.reused_bytes == 0,
                "unshared proofs reported a reuse",
            )?;
        }
        if self.mode == Mode::Whole {
            ensure(
                !self.shared
                    && self.frame_reads == 0
                    && self.frame_bytes == 0
                    && self.catalog_lookups == 0
                    && self.catalog_bytes == 0
                    && self.cache_lookups == 0
                    && self.cache_bytes == 0
                    && self.anchor_reads == 0
                    && self.anchor_bytes == 0,
                "whole reads counted proof or frame work",
            )?;
        }
        Ok(())
    }
}
