//! The coded placement arithmetic: bucket rows, their slot vectors and the
//! repair-link peak. Every value is derived from object lengths and digests.
use super::layout::Policy;
use crate::check_store::tier_code;
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

/// Physical slot directories; slot `2*g + bit` holds group `g`.
pub(crate) const MEMBERS: usize = 8;
/// Coded groups, one slot pair each.
pub(crate) const GROUPS: usize = 4;
/// Bucket rows the cycle and balanced policies schedule into.
pub(crate) const BUCKETS: usize = 8;

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent coded placement: {why}"))
}

fn sum(values: impl IntoIterator<Item = u64>) -> Result<u64, GoalError> {
    values
        .into_iter()
        .try_fold(0u64, |total, value| total.checked_add(value))
        .ok_or_else(|| invalid("a placement byte total overflowed"))
}

/// One routed original object: its sealed length and whole-object digest.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Object {
    pub length: u64,
    pub digest: [u8; 32],
}

impl Object {
    /// The half-shard length every one of the four roles carries.
    pub(crate) fn piece(&self) -> u64 {
        self.length.div_ceil(2)
    }

    /// Odd lengths carry one zero pad byte in the odd-byte shard.
    pub(crate) fn odd(&self) -> bool {
        self.length % 2 == 1
    }
}

/// The low bit of group `group`'s slot in bucket `bucket`: bits 0, 1 and 2 for
/// the first three groups and their parity for the fourth. Any two groups then
/// see every slot combination exactly twice per cycle.
pub(crate) fn bit(bucket: u8, group: usize) -> u8 {
    match group {
        0..=2 => (bucket >> group) & 1,
        3 => bucket.count_ones() as u8 & 1,
        _ => 0,
    }
}

/// The slot holding group `group` of a bucket row.
pub(crate) fn slot(bucket: u8, group: usize) -> u8 {
    2 * group as u8 + bit(bucket, group)
}

/// The bucket of every object in ordinal order, or `None` for the digest policy
/// whose four slot bits come from the whole digest instead of one row.
pub(crate) fn buckets(policy: Policy, objects: &[Object]) -> Result<Option<Vec<u8>>, GoalError> {
    match policy {
        Policy::Digest => Ok(None),
        Policy::Cycle => Ok(Some(
            (0..objects.len())
                .map(|ordinal| (ordinal % BUCKETS) as u8)
                .collect(),
        )),
        Policy::Balanced => {
            let mut load = [0u64; BUCKETS];
            let mut rows = Vec::with_capacity(objects.len());
            for object in objects {
                let mut best = 0usize;
                for candidate in 1..BUCKETS {
                    if load[candidate] < load[best] {
                        best = candidate;
                    }
                }
                load[best] = load[best]
                    .checked_add(object.piece())
                    .ok_or_else(|| invalid("the accumulated row total overflowed"))?;
                rows.push(best as u8);
            }
            Ok(Some(rows))
        }
    }
}

/// Every derived placement total and the role slots it implies.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Layout {
    pub bucket_bytes: [u64; BUCKETS],
    pub slot_bytes: [u64; MEMBERS],
    pub odd: u64,
    /// The slot of each group for each object, in ordinal order.
    pub slots: Vec<[u8; GROUPS]>,
    pub peak_link_bytes: u64,
}

/// The slots of all four groups for one object, in role-rotation order.
pub(crate) fn slots_of(row: Option<u8>, digest: &[u8; 32]) -> [u8; GROUPS] {
    let mut slots = [0u8; GROUPS];
    for (group, assigned) in slots.iter_mut().enumerate() {
        *assigned = match row {
            Some(bucket) => slot(bucket, group),
            None => tier_code::slot(digest, group as u8),
        };
    }
    slots
}

/// The exact placement of every object and the busiest repair link.
pub(crate) fn layout(policy: Policy, objects: &[Object]) -> Result<Layout, GoalError> {
    let rows = buckets(policy, objects)?;
    let mut bucket_bytes = [0u64; BUCKETS];
    let mut slot_bytes = [0u64; MEMBERS];
    let mut slots = Vec::with_capacity(objects.len());
    let mut odd = 0u64;
    for (ordinal, object) in objects.iter().enumerate() {
        let piece = object.piece();
        let row = rows.as_ref().map(|rows| rows[ordinal]);
        if let Some(bucket) = row {
            let total = &mut bucket_bytes[usize::from(bucket)];
            *total = total
                .checked_add(piece)
                .ok_or_else(|| invalid("the bucket byte total overflowed"))?;
        }
        let assigned = slots_of(row, &object.digest);
        for slot in assigned {
            let total = &mut slot_bytes[usize::from(slot)];
            *total = total
                .checked_add(piece)
                .ok_or_else(|| invalid("the slot byte total overflowed"))?;
        }
        odd += u64::from(object.odd());
        slots.push(assigned);
    }
    Ok(Layout {
        peak_link_bytes: peak(objects, &slots)?,
        bucket_bytes,
        slot_bytes,
        odd,
        slots,
    })
}

/// The largest directed slot-to-slot load over all ordered group repairs: the
/// target group is rebuilt from the two surviving groups while one other is
/// withheld, so every ordered pair of an object's four role slots is counted.
fn peak(objects: &[Object], slots: &[[u8; GROUPS]]) -> Result<u64, GoalError> {
    let mut links = [[0u64; MEMBERS]; MEMBERS];
    for (ordinal, object) in objects.iter().enumerate() {
        let piece = object.piece();
        for from in slots[ordinal] {
            for to in slots[ordinal] {
                if from == to {
                    continue;
                }
                let link = &mut links[usize::from(from)][usize::from(to)];
                *link = link
                    .checked_add(piece)
                    .ok_or_else(|| invalid("a repair link total overflowed"))?;
            }
        }
    }
    Ok(links.iter().flatten().copied().max().unwrap_or(0))
}

/// How many bucket rows feed one directed link of one repair. The cycle's
/// strength-two rows make this exactly two for every repaired group pair.
#[cfg(test)]
pub(crate) fn link_rows(bucket: u8, from_group: usize, to_group: usize, from: u8, to: u8) -> bool {
    slot(bucket, from_group) == from && slot(bucket, to_group) == to
}

/// The half-shard total of a list of objects.
pub(crate) fn halves(objects: &[Object]) -> Result<u64, GoalError> {
    sum(objects.iter().map(Object::piece))
}
