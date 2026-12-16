//! The offline `repair-code` page and one slot directory's share of it.
use super::{PAGE_MAX, PIECE_MAX, ROLES, ensure, invalid, prefix};
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

/// Fields of a page that also recorded copy-on-write replacement.
pub(crate) const REFLINK_FIELDS: usize = 17;

/// One slot directory's share of an offline `repair-code` page.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Member {
    /// Pieces probed; at most one per selected object.
    pub checked: u64,
    pub missing: u64,
    pub damaged: u64,
    /// A missing piece this page created, even when rebuilt from donors.
    pub created: u64,
    /// A corrupt piece this page rewrote.
    pub repaired: u64,
    /// Half-spans read to verify or rebuild, excluding read-back; a corrupt
    /// piece of the right length is included.
    pub read_bytes: u64,
    pub written_bytes: u64,
    pub readback_bytes: u64,
}

impl Member {
    fn check(&self, objects: u64, shard_bytes: u64) -> Result<(), GoalError> {
        let work = self.created.saturating_add(self.repaired);
        ensure(
            self.checked <= objects
                && self
                    .missing
                    .checked_add(self.damaged)
                    .is_some_and(|bad| bad <= self.checked)
                && self.created <= self.missing
                && self.repaired <= self.damaged,
            "slot probes exceed the selected objects or its own findings",
        )?;
        ensure(
            self.read_bytes <= (self.checked - self.missing).saturating_mul(PIECE_MAX)
                && self.read_bytes >= self.checked - self.missing - self.damaged
                && self.written_bytes <= work.saturating_mul(PIECE_MAX)
                && self.readback_bytes >= self.written_bytes
                && self.readback_bytes <= work.saturating_mul(PIECE_MAX)
                && (work == 0) == (self.readback_bytes == 0)
                && self.read_bytes <= shard_bytes
                && self.readback_bytes <= shard_bytes,
            "slot reads, writes and read-backs disagree",
        )
    }
}

/// One flat offline `repair-code` page. `next` continues at `through` until the
/// page finished the external prefix.
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Repair {
    pub store_id: [u8; 16],
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub after: u64,
    pub through: u64,
    #[serde(deserialize_with = "Option::deserialize")]
    pub next: Option<u64>,
    /// The group this page checked first and may rewrite.
    #[serde(deserialize_with = "Option::deserialize")]
    pub group: Option<u8>,
    /// The group this page never read.
    #[serde(deserialize_with = "Option::deserialize")]
    pub withhold: Option<u8>,
    pub scanned_ranges: u64,
    /// Half-spans of every selected object, summed over the page.
    pub shard_bytes: u64,
    pub source_read_bytes: u64,
    pub pair_checks: u64,
    pub pair_rejections: u64,
    pub members: [Member; 8],
}

impl Repair {
    pub(crate) fn parse(value: serde_json::Value) -> Result<Self, GoalError> {
        Self::parse_with(value, false)
    }

    /// One offline page whose pieces are grouped into immutable extent files:
    /// one replaced file may carry several missing or damaged pieces.
    fn parse_with(value: serde_json::Value, grouped: bool) -> Result<Self, GoalError> {
        let fields = value
            .as_object()
            .ok_or_else(|| invalid("repair reply is not an object"))?
            .len();
        if fields != 16
            || value.get("next").is_none()
            || value.get("group").is_none()
            || value.get("withhold").is_none()
        {
            return Err(invalid(
                "repair reply does not carry the 16 documented fields",
            ));
        }
        let repair: Self = serde_json::from_value(value)
            .map_err(|error| invalid(&format!("repair reply shape is wrong: {error}")))?;
        repair.check_with(grouped)?;
        Ok(repair)
    }

    /// Parse a page that opted into copy-on-write repair: the sixteen page
    /// fields plus the one recorded `reflink` object.
    pub(crate) fn parse_reflink(
        value: serde_json::Value,
    ) -> Result<(Self, crate::check_store::reflink::Reflink), GoalError> {
        let mut object = value
            .as_object()
            .cloned()
            .ok_or_else(|| invalid("repair reply is not an object"))?;
        if object.len() != REFLINK_FIELDS {
            return Err(invalid(
                "a reflink repair reply does not carry the seventeen documented fields",
            ));
        }
        let reflink = object
            .remove("reflink")
            .ok_or_else(|| invalid("a reflink repair reply has no reflink record"))?;
        let reflink = crate::check_store::reflink::Reflink::parse(reflink)?;
        let page = Self::parse_with(serde_json::Value::Object(object), true)?;
        Ok((page, reflink))
    }

    fn check_with(&self, grouped: bool) -> Result<(), GoalError> {
        prefix(
            self.head,
            self.external_through,
            self.external_ranges,
            self.external_bytes,
        )?;
        ensure(
            self.after <= self.through && self.through <= self.external_through,
            "the page range is outside the external prefix",
        )?;
        ensure(
            self.group.is_none_or(|role| role < ROLES)
                && self.withhold.is_none_or(|role| role < ROLES)
                && self
                    .withhold
                    .is_none_or(|role| self.group.is_some_and(|target| target != role)),
            "the target or withheld role is outside the four coded groups",
        )?;
        ensure(
            self.scanned_ranges <= PAGE_MAX.min(self.external_ranges)
                && self.scanned_ranges <= self.through - self.after
                && (self.scanned_ranges > 0 || self.next.is_none())
                && (self.through - self.after).div_ceil(256) <= self.scanned_ranges
                && (self.scanned_ranges == 0) == (self.after == self.through),
            "the page scans more than 256 ranges or more than its positions",
        )?;
        ensure(
            match self.next {
                Some(next) => next == self.through && self.through < self.external_through,
                None => self.through == self.external_through,
            },
            "the continuation is not the page endpoint",
        )?;
        let objects = self.scanned_ranges;
        ensure(
            objects <= self.through - self.after
                && (objects == 0) == (self.shard_bytes == 0)
                && self.shard_bytes >= objects
                && self.shard_bytes <= objects.saturating_mul(PIECE_MAX),
            "the coded half-spans of the page disagree with its objects",
        )?;
        ensure(
            self.source_read_bytes == 0
                || (self.group.is_none()
                    && self
                        .shard_bytes
                        .checked_mul(2)
                        .is_some_and(|n| self.source_read_bytes <= n)
                    && self
                        .shard_bytes
                        .checked_mul(2)
                        .and_then(|n| n.checked_sub(objects))
                        .is_some_and(|n| self.source_read_bytes >= n)),
            "the legacy source reads do not match the page's objects",
        )?;
        let mut totals = [0u64; 4];
        for (i, member) in self.members.iter().enumerate() {
            member.check(objects, self.shard_bytes)?;
            let target = self.group.is_none_or(|g| usize::from(g) == i / 2);
            ensure(
                if target && grouped {
                    member.created <= member.missing && member.repaired <= member.damaged
                } else if target {
                    member.created == member.missing && member.repaired == member.damaged
                } else {
                    member.created == 0 && member.repaired == 0
                },
                "wrong group repaired",
            )?;
            let work = member.created.saturating_add(member.repaired);
            for (index, value) in [
                member.checked,
                work,
                member.written_bytes,
                member.readback_bytes,
            ]
            .into_iter()
            .enumerate()
            {
                totals[index] = totals[index]
                    .checked_add(value)
                    .ok_or_else(|| invalid("repair totals overflow"))?;
            }
        }
        for (g, group) in self.members.as_chunks::<2>().0.iter().enumerate() {
            let probes = group[0].checked + group[1].checked;
            ensure(
                if self.withhold == Some(g as u8) {
                    probes == 0
                } else if self.group.is_none_or(|target| usize::from(target) == g) {
                    probes == objects
                } else {
                    probes <= objects
                },
                "invalid group probe count",
            )?;
        }
        let [checked, work, written, readback] = totals;
        ensure(
            match self.group {
                None => checked == objects.saturating_mul(u64::from(ROLES)),
                Some(_) => {
                    checked >= objects
                        && checked <= objects.saturating_mul(u64::from(ROLES))
                        && written <= self.shard_bytes
                }
            },
            "the target or the full scrub probed the wrong pieces or rewrote more",
        )?;
        ensure(
            work <= checked
                && written <= work.saturating_mul(PIECE_MAX)
                && written <= self.shard_bytes.saturating_mul(u64::from(ROLES))
                && readback >= written
                && (work == 0) == (readback == 0)
                && self.pair_checks <= objects.saturating_mul(6)
                && self.pair_rejections <= self.pair_checks
                && if self.source_read_bytes > 0 {
                    self.pair_checks == 0
                } else {
                    self.pair_checks - self.pair_rejections == objects
                        && self.read_bytes_total() >= 2 * self.shard_bytes
                },
            "the repair probes, pairs or rewrite charges disagree",
        )
    }

    pub(crate) fn bound(&self, store: [u8; 16]) -> Result<(), GoalError> {
        ensure(self.store_id == store, "repair page names another store")
    }

    /// Half-spans read to verify or rebuild, excluding read-back.
    pub(crate) fn read_bytes_total(&self) -> u64 {
        self.members.iter().map(|member| member.read_bytes).sum()
    }

    pub(crate) fn readback_bytes_total(&self) -> u64 {
        self.members
            .iter()
            .map(|member| member.readback_bytes)
            .sum()
    }

    pub(crate) fn created_total(&self) -> u64 {
        self.members.iter().map(|member| member.created).sum()
    }

    pub(crate) fn repaired_total(&self) -> u64 {
        self.members.iter().map(|member| member.repaired).sum()
    }

    pub(crate) fn written_bytes_total(&self) -> u64 {
        self.members.iter().map(|member| member.written_bytes).sum()
    }
}
