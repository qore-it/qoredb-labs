//! Read the coded tier back and check it against the plan, byte by byte.

use super::{code, ensure, invalid};
use qoredb_goals::GoalError;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Component, Path};

/// Relative `slot-i/NAME` path of one coded file.
pub(super) fn split(relative: &Path) -> Result<(usize, &str), GoalError> {
    let mut parts = relative.components();
    let (Some(Component::Normal(slot)), Some(Component::Normal(name)), None) =
        (parts.next(), parts.next(), parts.next())
    else {
        return Err(invalid("coded path must be slot-i/NAME"));
    };
    let slot = slot
        .to_str()
        .and_then(|slot| slot.strip_prefix("slot-"))
        .and_then(|slot| slot.parse::<usize>().ok())
        .ok_or_else(|| invalid("coded path must be slot-i/NAME"))?;
    let name = name
        .to_str()
        .ok_or_else(|| invalid("non-UTF-8 coded file name"))?;
    Ok((slot, name))
}

impl super::Plan {
    /// Read every extent back and rebuild each range from the k-row basis.
    pub(super) fn replay(&self, tier: &Path, groups: usize, k: usize) -> Result<(), GoalError> {
        let slots = 2 * groups;
        let mut links = vec![vec![0u64; slots]; slots];
        let mut planned = 0u64;
        let mut at = 0usize;
        for (extent, &count) in self.counts.iter().enumerate() {
            let mut media: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
            for (relative, &unit) in &self.file_units {
                if unit != extent {
                    continue;
                }
                let (slot, _) = split(relative)?;
                let bytes = self
                    .files
                    .get(relative)
                    .ok_or_else(|| invalid("unmapped coded file"))?;
                let mut found = Vec::with_capacity(bytes.len());
                std::fs::File::open(tier.join(relative))?
                    .take(bytes.len() as u64 + 1)
                    .read_to_end(&mut found)?;
                ensure(found == *bytes, "coded file differs from the oracle")?;
                ensure(media.insert(slot, found).is_none(), "duplicate coded file")?;
            }
            let mut cursors = vec![0usize; slots];
            let mut total = 0u64;
            for index in at..at + count {
                let object = self
                    .objects
                    .get(index)
                    .ok_or_else(|| invalid("missing control object"))?;
                let rows_of_bytes = usize::try_from(code::piece(object.length, k))
                    .map_err(|_| invalid("unbounded coded row"))?;
                let roles = self
                    .roles
                    .get(index)
                    .ok_or_else(|| invalid("missing coded roles"))?;
                ensure(roles.len() == groups, "coded role count mismatch")?;
                ensure(
                    roles.iter().enumerate().all(|(role, slot)| {
                        *slot < slots && slot / 2 == (usize::from(object.digest[0]) + role) % groups
                    }),
                    "coded role outside its group",
                )?;
                let mut rows = Vec::with_capacity(groups);
                for &slot in roles {
                    let bytes = media
                        .get(&slot)
                        .ok_or_else(|| invalid("missing coded row"))?;
                    let start = cursors[slot];
                    let end = start + rows_of_bytes;
                    ensure(end <= bytes.len(), "coded extent is short")?;
                    rows.push(&bytes[start..end]);
                    cursors[slot] = end;
                }
                let first = index % groups;
                let basis = (0..k)
                    .map(|step| (first + step) % groups)
                    .collect::<Vec<_>>();
                let pieces = basis.iter().map(|&role| rows[role]).collect::<Vec<_>>();
                let raw = code::recover(&basis, &pieces, k, object.length)
                    .ok_or_else(|| invalid("coded rows do not recover the control object"))?;
                ensure(
                    Sha256::digest(&raw).as_slice() == object.digest,
                    "recovered object differs from the control digest",
                )?;
                let rebuilt = code::encode(&raw, k);
                ensure(
                    rebuilt
                        .iter()
                        .zip(&rows)
                        .all(|(row, found)| row.as_slice() == *found),
                    "coded parity mismatch",
                )?;
                for &source in roles {
                    for &target in roles {
                        if source != target {
                            links[source][target] = super::checked(
                                links[source][target].checked_add(rows_of_bytes as u64),
                            )?;
                        }
                    }
                }
                total = super::checked(total.checked_add(rows_of_bytes as u64))?;
            }
            at += count;
            for (slot, cursor) in cursors.iter().enumerate() {
                let length = media.get(&slot).map_or(0, Vec::len);
                ensure(*cursor == length, "unclaimed coded extent bytes")?;
            }
            for group in 0..groups {
                let held: usize = (0..2)
                    .map(|half| media.get(&(2 * group + half)).map_or(0, Vec::len))
                    .sum();
                ensure(held as u64 == total, "coded group byte total mismatch")?;
            }
            planned = super::checked(planned.checked_add(total))?;
        }
        ensure(at == self.objects.len(), "unclaimed coded ranges")?;
        ensure(
            links == self.links && planned == self.group_bytes,
            "coded media does not match the plan",
        )
    }
}
