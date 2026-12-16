//! The ordered pieces of one grouped extent file, derived from the sealed
//! objects and their digest-driven role slots alone.
use super::ensure;
use crate::check_store::placement::Object;
use crate::check_store::tier_code;
use qoredb_goals::GoalError;

/// One piece of one extent file: the sealed range and role it carries, its
/// offset inside the file and its half-shard length.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Piece {
    pub range: u64,
    pub role: u8,
    pub offset: u64,
    pub length: u64,
}

/// Every piece of `extent`'s file in `slot`, in file order.
pub(crate) fn pieces(
    objects: &[Object],
    counts: &[u64],
    extent: usize,
    slot: u8,
) -> Result<Vec<Piece>, GoalError> {
    let first: usize = counts
        .iter()
        .take(extent)
        .map(|count| *count as usize)
        .sum();
    let count = *counts
        .get(extent)
        .ok_or_else(|| super::invalid("the piece map names a missing extent"))?
        as usize;
    let ranges = objects
        .get(first..first + count)
        .ok_or_else(|| super::invalid("the piece map exceeds the sealed objects"))?;
    ensure(!ranges.is_empty(), "an extent holds no sealed range to map")?;
    let mut mapped = Vec::new();
    let mut offset = 0u64;
    for (index, object) in ranges.iter().enumerate() {
        for role in 0..tier_code::ROLES {
            if tier_code::role_slot(&object.digest, role) != slot {
                continue;
            }
            let length = object.piece();
            mapped.push(Piece {
                range: (first + index) as u64,
                role,
                offset,
                length,
            });
            offset = offset
                .checked_add(length)
                .ok_or_else(|| super::invalid("an extent file length overflowed"))?;
        }
    }
    ensure(
        !mapped.is_empty(),
        "the named slot holds no piece of this extent",
    )?;
    Ok(mapped)
}

/// The whole file length of one mapped extent file.
pub(crate) fn file_bytes(mapped: &[Piece]) -> u64 {
    mapped.iter().map(|piece| piece.length).sum()
}

/// The damaged piece count and the bytes those spans cover.
pub(crate) fn damage(mapped: &[Piece], damaged: &[u64]) -> Result<(u64, u64), GoalError> {
    let mut bytes = 0u64;
    for index in damaged {
        let piece = mapped
            .get(*index as usize)
            .ok_or_else(|| super::invalid("a damaged piece is outside the file"))?;
        bytes = bytes
            .checked_add(piece.length)
            .ok_or_else(|| super::invalid("a damaged byte total overflowed"))?;
    }
    ensure(
        damaged.len() as u64 <= mapped.len() as u64,
        "more pieces were damaged than the file carries",
    )?;
    Ok((damaged.len() as u64, bytes))
}
