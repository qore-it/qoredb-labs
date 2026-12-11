use redb::{ReadableTable, Table};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{Extents, Locator, Piece, Unit, publish_layout, replace_locator, store_extents};
use crate::error::StorageResult;
use crate::{Error, Result, Store, observe_health, schema::FRAMES};

const MAGIC: &[u8] = b"QPK1";
const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_MEMBERS: u64 = 32;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PackSeal {
    pub first: u64,
    pub last: u64,
    pub bytes: usize,
    pub sha256: [u8; 32],
}

impl PackSeal {
    pub fn name(self) -> String {
        pack_name(self.first, self.last)
    }
}

fn pack_name(first: u64, last: u64) -> String {
    format!("pack-{first:020}-{last:020}.qpk")
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PackPosition {
    pub seal: PackSeal,
    pub offset: usize,
}

impl PackPosition {
    pub fn valid_for(self, len: usize) -> bool {
        valid_range(self.seal.first, self.seal.last)
            && (MAGIC.len() + 2..=MAX_BYTES).contains(&self.seal.bytes)
            && self.offset >= MAGIC.len()
            && self
                .offset
                .checked_add(len)
                .is_some_and(|end| end <= self.seal.bytes)
    }
}

fn valid_range(first: u64, last: u64) -> bool {
    first != 0
        && last
            .checked_sub(first)
            .is_some_and(|delta| (1..MAX_MEMBERS).contains(&delta))
}

struct Member {
    seq: u64,
    locator: Locator,
    piece: Piece,
}

impl Member {
    fn replace(
        mut self,
        frames: &mut Table<'_, u64, &[u8]>,
        unit: Unit,
        piece: Piece,
    ) -> Result<()> {
        self.locator.pieces[unit.index()] = Some(piece);
        replace_locator(frames, self.seq, &self.locator)
    }
}

fn members(
    frames: &Table<'_, u64, &[u8]>,
    unit: Unit,
    first: u64,
    last: u64,
) -> Result<Vec<Member>> {
    (first..=last)
        .map(|seq| {
            let raw = frames
                .get(seq)
                .storage()?
                .ok_or(Error::Corrupt("pack member locator is missing"))?;
            let locator = Locator::parse(raw.value())?;
            let piece = locator.pieces[unit.index()].ok_or(Error::Invalid(
                "pack range includes a transaction outside this unit",
            ))?;
            Ok(Member {
                seq,
                locator,
                piece,
            })
        })
        .collect()
}

fn published_pack(members: &[Member], first: u64, last: u64) -> Result<Option<(PackSeal, bool)>> {
    let first_member = members.first().ok_or(Error::Corrupt("empty pack range"))?;
    let Some(first_pos) = first_member.piece.packed else {
        if members.iter().any(|member| member.piece.packed.is_some()) {
            return Err(Error::Invalid("requested pack overlaps a published pack"));
        }
        return Ok(None);
    };
    let seal = first_pos.seal;
    if (seal.first, seal.last) != (first, last) {
        return Err(Error::Invalid("requested pack overlaps a published pack"));
    }
    let relocated = first_member.piece.relocated;
    let mut offset = MAGIC.len();
    for member in members {
        if member.piece.packed != Some(PackPosition { seal, offset })
            || member.piece.relocated != relocated
        {
            return Err(Error::Corrupt("pack member locators disagree"));
        }
        offset += member.piece.stored_bytes;
    }
    if offset != seal.bytes {
        return Err(Error::Corrupt("pack members do not cover sealed bytes"));
    }
    Ok(Some((seal, relocated)))
}

fn load_verified(
    extents: &Extents,
    unit: Unit,
    members: &[Member],
    seal: PackSeal,
    relocated: bool,
) -> Result<Vec<u8>> {
    let bytes = extents.slots.read_pack(unit, relocated, seal)?;
    if !bytes.starts_with(MAGIC) || Sha256::digest(&bytes).as_slice() != seal.sha256 {
        return Err(Error::Corrupt("pack differs from its seal"));
    }
    let mut offset = MAGIC.len();
    for member in members {
        let end = offset + member.piece.stored_bytes;
        if Sha256::digest(&bytes[offset..end]).as_slice() != member.piece.sha256 {
            return Err(Error::Corrupt("packed fragment differs from its locator"));
        }
        offset = end;
    }
    Ok(bytes)
}

/// Packs an already committed closed range on one unit. The old fragments
/// remain available to existing catalog snapshots.
pub fn seal(store: &mut Store, first: u64, last: u64, unit: Unit) -> Result<bool> {
    let extents = store_extents(store)?;
    observe_health(&store.poisoned, || {
        if !valid_range(first, last) || last >= store.info()?.head {
            return Err(Error::Invalid(
                "pack must cover 2..=32 transactions before the tail",
            ));
        }
        let tx = store.begin_write()?;
        {
            let mut frames = tx.open_table(FRAMES).storage()?;
            let members = members(&frames, unit, first, last)?;
            if let Some((seal, relocated)) = published_pack(&members, first, last)? {
                load_verified(extents, unit, &members, seal, relocated)?;
                return Ok(false);
            }
            let mut bytes = MAGIC.to_vec();
            let mut offsets = Vec::with_capacity(members.len());
            for member in &members {
                if member.piece.stored_bytes > MAX_BYTES - bytes.len() {
                    return Err(Error::Limit("pack exceeds 16 MiB"));
                }
                offsets.push(bytes.len());
                bytes.extend_from_slice(&extents.read_piece(member.seq, unit, member.piece)?);
            }
            let seal = PackSeal {
                first,
                last,
                bytes: bytes.len(),
                sha256: Sha256::digest(&bytes).into(),
            };
            extents.slots.stage_pack(unit, false, seal, &bytes)?;
            for (member, offset) in members.into_iter().zip(offsets) {
                let piece = Piece {
                    packed: Some(PackPosition { seal, offset }),
                    relocated: false,
                    ..member.piece
                };
                member.replace(&mut frames, unit, piece)?;
            }
        }
        publish_layout(store, tx)?;
        Ok(true)
    })
}

pub(super) fn relocate(
    extents: &Extents,
    frames: &mut Table<'_, u64, &[u8]>,
    seq: u64,
    unit: Unit,
    piece: Piece,
    pos: PackPosition,
) -> Result<bool> {
    let PackSeal { first, last, .. } = pos.seal;
    if !(first..=last).contains(&seq) {
        return Err(Error::Corrupt("fragment sequence is outside its pack"));
    }
    let members = members(frames, unit, first, last)?;
    if published_pack(&members, first, last)? != Some((pos.seal, piece.relocated)) {
        return Err(Error::Corrupt("relocated pack locators disagree"));
    }
    let bytes = load_verified(extents, unit, &members, pos.seal, piece.relocated)?;
    if piece.relocated {
        return Ok(false);
    }
    extents.slots.stage_pack(unit, true, pos.seal, &bytes)?;
    for member in members {
        let moved = Piece {
            relocated: true,
            ..member.piece
        };
        member.replace(frames, unit, moved)?;
    }
    Ok(true)
}

#[cfg(test)]
fn pack_path(
    root: &std::path::Path,
    unit: Unit,
    first: u64,
    last: u64,
    relocated: bool,
) -> std::path::PathBuf {
    root.join(unit.directory(relocated))
        .join(pack_name(first, last))
}

#[cfg(test)]
mod tests;
