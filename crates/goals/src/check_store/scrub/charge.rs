//! The exact sweep charges, derived from the sealed objects and the four-group
//! role rotation alone. Nothing here reads a service reply.
use super::report::{MemberWork, Work};
use super::{MEMBERS, RECORD_BYTES, ROUTE_BYTES, ensure, invalid};
use crate::check_store::placement::{Object, RANGES};
use crate::check_store::tier_code;
use qoredb_goals::GoalError;

/// One tampered piece: the one-based range ordinal and the role whose bytes
/// differ from the verified reconstruction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Damage {
    pub range: u64,
    pub role: u8,
}

/// The three documented sweep shapes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Sweep {
    /// `sweeps` complete sweeps and then `prefix` ranges of the next.
    Healthy {
        sweeps: u64,
        prefix: u64,
        damage: Option<Damage>,
    },
    /// The automatic pass of a bind that withholds `withheld` and finds the
    /// replacement `emptied` present but holding no piece.
    Withheld { withheld: u8, emptied: u8 },
    /// The explicit return of `returned` with one helper per range.
    Returned { returned: u8 },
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
    /// The observed record must carry exactly this work.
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
        for (slot, (got, expected)) in work.members.iter().zip(&self.members).enumerate() {
            if got != expected {
                return format!("slot {slot}: {got:?} != {expected:?}");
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

    fn add_member(&mut self, slot: usize, piece: u64) {
        self.members[slot].checked += 1;
        self.members[slot].read_bytes += piece;
    }

    fn add_missing(&mut self, slot: usize, piece: u64) {
        self.members[slot].checked += 1;
        self.members[slot].missing += 1;
        self.members[slot].created += 1;
        self.members[slot].written_bytes += piece;
        self.members[slot].readback_bytes += piece;
    }

    fn add_damaged(&mut self, slot: usize, piece: u64) {
        self.members[slot].checked += 1;
        self.members[slot].read_bytes += piece;
        self.members[slot].damaged += 1;
        self.members[slot].repaired += 1;
        self.members[slot].written_bytes += piece;
        self.members[slot].readback_bytes += piece;
    }

    fn add_passes(&mut self, other: &Self, n: u64) -> Result<(), GoalError> {
        let add = |value: &mut u64, step: u64| -> Result<(), GoalError> {
            *value = step
                .checked_mul(n)
                .and_then(|v| v.checked_add(*value))
                .ok_or_else(|| invalid("sweep charge overflow"))?;
            Ok(())
        };
        add(&mut self.scanned_ranges, other.scanned_ranges)?;
        add(&mut self.shard_bytes, other.shard_bytes)?;
        add(&mut self.pair_checks, other.pair_checks)?;
        add(&mut self.pair_rejections, other.pair_rejections)?;
        for (slot, member) in self.members.iter_mut().zip(&other.members) {
            add(&mut slot.checked, member.checked)?;
            add(&mut slot.missing, member.missing)?;
            add(&mut slot.damaged, member.damaged)?;
            add(&mut slot.created, member.created)?;
            add(&mut slot.repaired, member.repaired)?;
            add(&mut slot.read_bytes, member.read_bytes)?;
            add(&mut slot.written_bytes, member.written_bytes)?;
            add(&mut slot.readback_bytes, member.readback_bytes)?;
        }
        Ok(())
    }
}

/// The half-shard length of every object, in range order.
pub(crate) fn pieces(objects: &[Object]) -> Result<Vec<u64>, GoalError> {
    ensure(
        objects.len() as u64 == RANGES
            && objects
                .iter()
                .all(|o| (1..=tier_code::PIECE_MAX).contains(&o.piece())),
        "the scrub fixture does not name sixteen sealed ranges",
    )?;
    Ok(objects.iter().map(Object::piece).collect())
}

/// Every half-shard byte of one complete pass.
pub(crate) fn half(objects: &[Object]) -> Result<u64, GoalError> {
    Ok(pieces(objects)?.iter().sum())
}

/// The slot holding one role of one range.
pub(crate) fn role_slot(object: &Object, role: u8) -> usize {
    usize::from(tier_code::role_slot(&object.digest, role))
}

/// The role of one group: the rotation names each of the four groups once.
pub(crate) fn role_of(object: &Object, group: u8) -> u8 {
    let lead = object.digest[0] % tier_code::GROUPS;
    (group + tier_code::GROUPS - lead) % tier_code::GROUPS
}

/// The helper of one returned group: the lowest role of another group.
pub(crate) fn helper_of(object: &Object, group: u8) -> u8 {
    (0..tier_code::ROLES)
        .find(|role| *role != role_of(object, group))
        .expect("four roles name four groups")
}

/// One role of one range: absent, present and matching, or present but
/// damaged.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Piece {
    Absent,
    Verified,
    Damaged,
}

impl Piece {
    fn present(self) -> bool {
        self != Piece::Absent
    }

    fn verified(self) -> bool {
        self == Piece::Verified
    }
}

/// The pair attempts and rejections of one range: roles are read in `order`,
/// an absent piece carries nothing to pair with, and every read before a
/// verified pair is tried against each earlier piece that carries bytes.
fn pairs(order: &[u8], piece: impl Fn(u8) -> Piece) -> (u64, u64) {
    let mut read: Vec<u8> = Vec::with_capacity(order.len());
    let (mut checks, mut rejected) = (0, 0);
    let mut found = false;
    for role in order {
        if !found && piece(*role).present() {
            for prior in &read {
                if !piece(*prior).present() {
                    continue;
                }
                checks += 1;
                if piece(*prior).verified() && piece(*role).verified() {
                    found = true;
                    break;
                }
                rejected += 1;
            }
        }
        read.push(*role);
    }
    (checks, rejected)
}

/// One complete pass over every sealed range in order.
fn pass(
    objects: &[Object],
    pieces: &[u64],
    roles: impl Fn(&Object) -> Result<Vec<u8>, GoalError>,
    piece: impl Fn(&Object, usize, u8) -> Piece,
) -> Result<Charge, GoalError> {
    let mut charge = Charge::default();
    for (index, (object, size)) in objects.iter().zip(pieces).enumerate() {
        let order = roles(object)?;
        ensure(
            !order.is_empty() && order.iter().all(|role| *role < tier_code::ROLES),
            "a scrub range reads no coded role or an undefined one",
        )?;
        let (checks, rejected) = pairs(&order, |role| piece(object, index, role));
        charge.pair_checks += checks;
        charge.pair_rejections += rejected;
        for role in &order {
            let slot = role_slot(object, *role);
            match piece(object, index, *role) {
                Piece::Absent => charge.add_missing(slot, *size),
                Piece::Verified => charge.add_member(slot, *size),
                Piece::Damaged => charge.add_damaged(slot, *size),
            }
        }
        charge.scanned_ranges += 1;
        charge.shard_bytes += *size;
    }
    Ok(charge)
}

/// One healthy pass: all four roles in ascending order, one of them possibly
/// carrying tampered bytes.
fn sweep_pass(
    objects: &[Object],
    pieces: &[u64],
    damage: Option<Damage>,
) -> Result<Charge, GoalError> {
    pass(
        objects,
        pieces,
        |_| Ok(vec![0, 1, 2, 3]),
        |_, index, role| match damage {
            Some(damage) if damage.role == role && damage.range == index as u64 + 1 => {
                Piece::Damaged
            }
            _ => Piece::Verified,
        },
    )
}

/// The exact charge of one documented sweep shape.
pub(crate) fn charge(objects: &[Object], sweep: Sweep) -> Result<Charge, GoalError> {
    let pieces = pieces(objects)?;
    let mut charge = match sweep {
        Sweep::Healthy {
            sweeps,
            prefix,
            damage,
        } => {
            ensure(
                prefix < RANGES,
                "a partial sweep must leave at least one range unseen",
            )?;
            ensure(
                damage.is_none() || sweeps >= 1,
                "a tampered piece needs one complete sweep to repair it",
            )?;
            let mut charge = Charge::default();
            if damage.is_some() {
                charge.add_passes(&sweep_pass(objects, &pieces, damage)?, 1)?;
            }
            charge.add_passes(
                &sweep_pass(objects, &pieces, None)?,
                sweeps - u64::from(damage.is_some()),
            )?;
            let mut part = Charge::default();
            for index in 0..prefix as usize {
                let object = &objects[index];
                for role in 0..tier_code::ROLES {
                    part.add_member(role_slot(object, role), pieces[index]);
                }
                part.scanned_ranges += 1;
                part.shard_bytes += pieces[index];
                part.pair_checks += 1;
            }
            charge.add_passes(&part, 1)?;
            charge.route_bytes = (sweeps * 2 + u64::from(prefix > 0))
                .checked_mul(ROUTE_BYTES)
                .ok_or_else(|| invalid("route charge overflow"))?;
            charge
        }
        Sweep::Withheld { withheld, emptied } => {
            ensure(
                withheld < tier_code::GROUPS && emptied < tier_code::GROUPS && withheld != emptied,
                "a withheld and an emptied group must be two coded groups",
            )?;
            let mut charge = pass(
                objects,
                &pieces,
                |object| {
                    Ok((0..tier_code::ROLES)
                        .filter(|role| tier_code::group(&object.digest, *role) != withheld)
                        .collect())
                },
                |object, _, role| {
                    if tier_code::group(&object.digest, role) == emptied {
                        Piece::Absent
                    } else {
                        Piece::Verified
                    }
                },
            )?;
            charge.route_bytes = 2 * ROUTE_BYTES;
            charge
        }
        Sweep::Returned { returned } => {
            ensure(
                returned < tier_code::GROUPS,
                "a returned group is not a coded group",
            )?;
            let mut charge = pass(
                objects,
                &pieces,
                |object| Ok(vec![role_of(object, returned), helper_of(object, returned)]),
                |_, _, _| Piece::Verified,
            )?;
            charge.route_bytes = 2 * ROUTE_BYTES;
            charge
        }
    };
    charge.record_bytes = charge
        .scanned_ranges
        .checked_mul(RECORD_BYTES)
        .ok_or_else(|| invalid("a record byte total overflowed"))?;
    Ok(charge)
}
