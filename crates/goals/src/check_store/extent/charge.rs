//! The grouped-extent charges, derived from the sealed objects, their role
//! rotation and the requested width alone. Nothing here reads a service reply.
use super::{INDEX_BYTES, ROUTE_BYTES, ensure};
use crate::check_store::placement::{Object, RANGES};
use crate::check_store::scrub::{MemberWork, Work};
use crate::check_store::tier_code::{self, ROLES};
use qoredb_goals::GoalError;

/// The eight slot directories one coded binding keeps.
pub(crate) const MEMBERS: usize = tier_code::MEMBERS as usize;

/// One immutable extent: the sealed ranges it groups and the one physical file
/// every occupied slot carries, with that file's logical pieces and bytes.
pub(crate) struct Sheet {
    /// Sealed ranges per extent, in range order.
    pub counts: Vec<u64>,
    /// Logical pieces per extent and slot; every piece is one range's role.
    pub pieces: Vec<[u64; MEMBERS]>,
    /// Bytes of the one file at each extent and slot; zero means no file.
    pub bytes: Vec<[u64; MEMBERS]>,
    /// Original sealed bytes of every extent, counted once.
    pub originals: Vec<u64>,
}

impl Sheet {
    pub(crate) fn derive(objects: &[Object], width: u64) -> Result<Self, GoalError> {
        ensure(
            objects.len() as u64 == RANGES
                && objects
                    .iter()
                    .all(|o| (1..=tier_code::OBJECT_MAX).contains(&o.length)),
            "the extent fixture does not name sixteen sealed ranges",
        )?;
        ensure(
            super::width(width),
            "the derived extent width is outside 2..=256",
        )?;
        let width = width as usize;
        let extents = objects.len().div_ceil(width);
        let mut sheet = Self {
            counts: vec![0; extents],
            pieces: vec![[0; MEMBERS]; extents],
            bytes: vec![[0; MEMBERS]; extents],
            originals: vec![0; extents],
        };
        for (index, object) in objects.iter().enumerate() {
            let extent = index / width;
            sheet.counts[extent] += 1;
            sheet.originals[extent] += object.length;
            for role in 0..ROLES {
                let slot = usize::from(tier_code::role_slot(&object.digest, role));
                sheet.pieces[extent][slot] += 1;
                sheet.bytes[extent][slot] += object.piece();
            }
        }
        Ok(sheet)
    }

    /// Every physical file: one per occupied slot of every extent.
    pub(crate) fn files(&self) -> u64 {
        self.pieces
            .iter()
            .flatten()
            .filter(|pieces| **pieces > 0)
            .count() as u64
    }

    /// Every coded byte of the whole grouped prefix.
    pub(crate) fn coded_bytes(&self) -> u64 {
        self.bytes.iter().flatten().sum()
    }

    /// Choose a file that must restore at least one intact neighbour.
    pub(crate) fn first_file(&self, extent: usize) -> Option<(usize, u64, u64)> {
        let (slot, &pieces) = self
            .pieces
            .get(extent)?
            .iter()
            .enumerate()
            .find(|(_, pieces)| **pieces >= 2)?;
        Some((slot, pieces, self.bytes[extent][slot]))
    }

    /// The original sealed bytes of the largest extent.
    pub(crate) fn max_extent_bytes(&self) -> u64 {
        self.originals.iter().copied().max().unwrap_or(0)
    }

    /// The occupied slots of one extent: one file each.
    pub(crate) fn occupied(&self, extent: usize, slot: usize) -> Option<u64> {
        let pieces = self.pieces.get(extent)?.get(slot).copied()?;
        (pieces > 0).then_some(self.bytes[extent][slot])
    }

    /// The first piece of one extent file: its range index and role, which is
    /// what a tampered file start damages.
    pub(crate) fn first_piece(
        objects: &[Object],
        counts: &[u64],
        extent: usize,
        slot: usize,
    ) -> Option<(usize, u8)> {
        let first: usize = counts
            .iter()
            .take(extent)
            .map(|count| *count as usize)
            .sum();
        let end = first + *counts.get(extent)? as usize;
        for (index, object) in objects.iter().enumerate().take(end).skip(first) {
            for role in 0..ROLES {
                if usize::from(tier_code::role_slot(&object.digest, role)) == slot {
                    return Some((index, role));
                }
            }
        }
        None
    }

    /// One rejected pair attempt for every earlier role that cannot pair.
    pub(crate) fn rejections(role: u8) -> (u64, u64) {
        match role {
            0 => (3, 3),
            1 => (1, 1),
            _ => (0, 0),
        }
    }
}

/// One independently derived cumulative work record.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Charge {
    pub scanned_ranges: u64,
    pub shard_bytes: u64,
    pub record_bytes: u64,
    pub route_bytes: u64,
    pub pair_checks: u64,
    pub pair_rejections: u64,
    pub members: [MemberWork; MEMBERS],
}

impl Charge {
    /// One scanned range: its half-shard and one pair attempt.
    fn scan(&mut self, object: &Object) -> Result<(), GoalError> {
        self.scanned_ranges += 1;
        self.pair_checks += 1;
        self.shard_bytes = self
            .shard_bytes
            .checked_add(object.piece())
            .ok_or_else(|| super::invalid("a shard byte total overflowed"))?;
        Ok(())
    }

    /// One checked and read piece.
    fn read(&mut self, slot: usize, object: &Object) -> Result<(), GoalError> {
        self.members[slot].checked += 1;
        self.members[slot].read_bytes =
            self.members[slot]
                .read_bytes
                .checked_add(object.piece())
                .ok_or_else(|| super::invalid("a slot read total overflowed"))?;
        Ok(())
    }

    /// One physical file written from verified helpers.
    fn write(&mut self, slot: usize, bytes: u64, created: bool) -> Result<(), GoalError> {
        let member = &mut self.members[slot];
        if created {
            member.created += 1;
        } else {
            member.repaired += 1;
        }
        member.written_bytes = member
            .written_bytes
            .checked_add(bytes)
            .ok_or_else(|| super::invalid("a written byte total overflowed"))?;
        member.readback_bytes = member
            .readback_bytes
            .checked_add(bytes)
            .ok_or_else(|| super::invalid("a read-back byte total overflowed"))?;
        Ok(())
    }

    fn seal(&mut self, sweeps: u64) -> Result<(), GoalError> {
        self.record_bytes = self
            .scanned_ranges
            .checked_mul(INDEX_BYTES)
            .ok_or_else(|| super::invalid("a record byte total overflowed"))?;
        self.route_bytes = sweeps
            .checked_mul(2 * ROUTE_BYTES)
            .ok_or_else(|| super::invalid("a route byte total overflowed"))?;
        Ok(())
    }

    fn plus(&mut self, other: &Self) -> Result<(), GoalError> {
        let add = |left: u64, right: u64| {
            left.checked_add(right)
                .ok_or_else(|| super::invalid("a sweep charge overflowed"))
        };
        self.scanned_ranges = add(self.scanned_ranges, other.scanned_ranges)?;
        self.shard_bytes = add(self.shard_bytes, other.shard_bytes)?;
        self.pair_checks = add(self.pair_checks, other.pair_checks)?;
        for (slot, member) in self.members.iter_mut().zip(&other.members) {
            slot.checked = add(slot.checked, member.checked)?;
            slot.missing = add(slot.missing, member.missing)?;
            slot.damaged = add(slot.damaged, member.damaged)?;
            slot.created = add(slot.created, member.created)?;
            slot.repaired = add(slot.repaired, member.repaired)?;
            slot.read_bytes = add(slot.read_bytes, member.read_bytes)?;
            slot.written_bytes = add(slot.written_bytes, member.written_bytes)?;
            slot.readback_bytes = add(slot.readback_bytes, member.readback_bytes)?;
        }
        Ok(())
    }

    /// True only when every charged field matches exactly.
    pub(crate) fn agrees(&self, work: &Work) -> bool {
        work.scanned_ranges == self.scanned_ranges
            && work.shard_bytes == self.shard_bytes
            && work.record_bytes == self.record_bytes
            && work.route_bytes == self.route_bytes
            && work.pair_checks == self.pair_checks
            && work.pair_rejections == self.pair_rejections
            && work.members == self.members
    }

    /// A compact description of the first charged field that differs.
    pub(crate) fn difference(&self, work: &Work) -> String {
        for (slot, (got, want)) in work.members.iter().zip(&self.members).enumerate() {
            if got != want {
                return format!("slot {slot}: {got:?} != {want:?}");
            }
        }
        format!(
            "scanned {} / {}, shard {} / {}, record {} / {}, route {} / {}, pairs {}+{} / {}+{}",
            work.scanned_ranges,
            self.scanned_ranges,
            work.shard_bytes,
            self.shard_bytes,
            work.record_bytes,
            self.record_bytes,
            work.route_bytes,
            self.route_bytes,
            work.pair_checks,
            work.pair_rejections,
            self.pair_checks,
            self.pair_rejections
        )
    }
}

/// The sweep shapes a grouped bind documents.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Sweep {
    /// `sweeps` complete sweeps, the first of which rewrites the named extent
    /// file after its first piece failed.
    Healthy {
        sweeps: u64,
        damage: Option<(usize, usize)>,
    },
    /// The automatic pass of a bind that withholds `withheld` and finds the
    /// replacement `emptied` present but holding no file.
    Withheld { withheld: u8, emptied: u8 },
    /// The explicit return of `returned`: one receiver piece and the lowest
    /// role of another group, for every range.
    Returned { returned: u8 },
}

/// One complete healthy pass over every physical file, in range order.
fn full(
    objects: &[Object],
    sheet: &Sheet,
    damage: Option<(usize, usize)>,
) -> Result<Charge, GoalError> {
    let mut charge = Charge::default();
    let mut first = 0usize;
    for (extent, count) in sheet.counts.iter().enumerate() {
        let count = *count as usize;
        let mut damaged = false;
        for object in &objects[first..first + count] {
            charge.scan(object)?;
            for role in 0..ROLES {
                let slot = usize::from(tier_code::role_slot(&object.digest, role));
                charge.read(slot, object)?;
                if damage == Some((extent, slot)) && !damaged {
                    damaged = true;
                    charge.members[slot].damaged += 1;
                }
            }
        }
        if let Some((target, slot)) = damage
            && target == extent
            && damaged
            && let Some(bytes) = sheet.occupied(extent, slot)
        {
            if let Some((_, role)) = Sheet::first_piece(objects, &sheet.counts, extent, slot) {
                let (checks, rejected) = Sheet::rejections(role);
                charge.pair_checks += checks;
                charge.pair_rejections += rejected;
            }
            charge.write(slot, bytes, false)?;
        }
        first += count;
    }
    charge.seal(1)?;
    Ok(charge)
}

/// The exact charge of one documented sweep shape.
pub(crate) fn charge(objects: &[Object], width: u64, sweep: Sweep) -> Result<Charge, GoalError> {
    let sheet = Sheet::derive(objects, width)?;
    match sweep {
        Sweep::Healthy { sweeps, damage } => {
            ensure(
                (1..=64).contains(&sweeps),
                "a healthy bind must have completed one bounded number of sweeps",
            )?;
            let mut charge = full(objects, &sheet, damage)?;
            if sweeps > 1 {
                let rest = full(objects, &sheet, None)?;
                for _ in 1..sweeps {
                    charge.plus(&rest)?;
                }
            }
            charge.seal(sweeps)?;
            Ok(charge)
        }
        Sweep::Withheld { withheld, emptied } => {
            let mut charge = Charge::default();
            let mut first = 0usize;
            for (extent, count) in sheet.counts.iter().enumerate() {
                let count = *count as usize;
                for object in &objects[first..first + count] {
                    charge.scan(object)?;
                    for role in 0..ROLES {
                        let slot = usize::from(tier_code::role_slot(&object.digest, role));
                        match (slot / 2) as u8 {
                            group if group == withheld => {}
                            group if group == emptied => {
                                charge.members[slot].checked += 1;
                                charge.members[slot].missing += 1;
                            }
                            _ => charge.read(slot, object)?,
                        }
                    }
                }
                for slot in 0..MEMBERS {
                    if slot / 2 == usize::from(emptied)
                        && let Some(bytes) = sheet.occupied(extent, slot)
                    {
                        charge.write(slot, bytes, true)?;
                    }
                }
                first += count;
            }
            charge.seal(1)?;
            Ok(charge)
        }
        Sweep::Returned { returned } => {
            let mut charge = Charge::default();
            for object in objects {
                charge.scan(object)?;
                for role in [
                    crate::check_store::scrub::role_of(object, returned),
                    crate::check_store::scrub::helper_of(object, returned),
                ] {
                    let slot = usize::from(tier_code::role_slot(&object.digest, role));
                    charge.read(slot, object)?;
                }
            }
            charge.seal(1)?;
            Ok(charge)
        }
    }
}
