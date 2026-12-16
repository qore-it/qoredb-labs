//! Derive the two surviving helpers and every per-slot charge from the sealed fixture.
use super::{
    Capability, EMPTIED, HELD, INTERVAL_MS, Kind, Reading, Reflink, Shape, WIDTH, ensure, pieces,
};
use crate::check_store::{
    extent::{
        Sheet,
        charge::{self, Charge, Sweep},
    },
    placement::{Object, RANGES},
    scrub::{Phase, Work, role_of},
    tier_code::{Repair, role_slot},
};
use qoredb_goals::GoalError;

pub(crate) fn file(sheet: &Sheet, group: Option<u8>) -> Result<(usize, u8), GoalError> {
    let mut best = (0, 0, 0);
    for (e, row) in sheet.pieces.iter().enumerate() {
        for (s, &n) in row.iter().enumerate() {
            if group.is_none_or(|g| usize::from(g) == s / 2) && n > best.2 {
                best = (e, s as u8, n);
            }
        }
    }
    ensure(
        best.2 >= 3,
        "no file with an intact neighbour after two faults",
    )?;
    Ok((best.0, best.1))
}

fn helpers(object: &Object, target: u8, withheld: Option<u8>) -> [u8; 2] {
    let mut others = (0..4)
        .filter(|&role| role != target && Some(role_slot(&object.digest, role) / 2) != withheld);
    [
        others.next().expect("first helper"),
        others.next().expect("second helper"),
    ]
}

// The target and first helper fail. With both helpers, pairs are tried in role order.
fn rejected(target: u8, first: u8) -> u64 {
    1 + u64::from(target < first)
}

pub(crate) fn offline(
    store: [u8; 16],
    objects: &[Object],
    sheet: &Sheet,
    capability: Capability,
    kind: Kind,
    faults: u64,
) -> Result<Shape, GoalError> {
    let (mut extent, mut slot) = file(sheet, None)?;
    let group = slot / 2;
    let held = (group + 1) % 4;
    if kind == Kind::Unexamined {
        (extent, slot) = file(sheet, Some(held))?;
    }
    let parts = pieces(objects, &sheet.counts, extent, slot)?;
    let count = parts.len() as u64;
    let bytes = sheet.bytes[extent][usize::from(slot)];
    let n = if kind == Kind::AllDamaged {
        count
    } else {
        faults
    };
    ensure(n <= count, "too many damaged pieces")?;
    let damaged: Vec<_> = (0..n).collect();
    let patched = super::pieces::damage(&parts, &damaged)?.1;
    let reflink = if kind == Kind::Eligible {
        Reflink::expected(capability, bytes, n, patched)
    } else {
        Reflink::default()
    };
    let mut page = Repair {
        store_id: store,
        head: RANGES,
        external_through: RANGES,
        external_ranges: RANGES,
        external_bytes: objects.iter().map(|o| o.length).sum(),
        after: 0,
        through: RANGES,
        next: None,
        group: Some(group),
        withhold: Some(held),
        scanned_ranges: RANGES,
        shard_bytes: objects.iter().map(Object::piece).sum(),
        source_read_bytes: 0,
        pair_checks: RANGES,
        pair_rejections: 0,
        members: Default::default(),
    };
    for (i, object) in objects.iter().enumerate() {
        let target = role_of(object, group);
        let [first, second] = helpers(object, target, Some(held));
        let target_slot = usize::from(role_slot(&object.digest, target));
        let index = parts.iter().position(|p| p.range == i as u64);
        let selected = kind != Kind::Unexamined && index.is_some();
        let unreadable = selected && matches!(kind, Kind::WrongLength | Kind::Missing);
        let corrupt = selected && index.is_some_and(|j| (j as u64) < n);
        let m = &mut page.members[target_slot];
        m.checked += 1;
        if !unreadable {
            m.read_bytes += object.piece();
        }
        if unreadable && kind == Kind::Missing {
            m.missing += 1;
        } else if unreadable || corrupt {
            m.damaged += 1;
        }
        if corrupt {
            let rejects = rejected(target, first);
            page.pair_rejections += rejects;
            page.pair_checks += rejects;
        }
        for role in [first, second]
            .into_iter()
            .take(if unreadable || corrupt { 2 } else { 1 })
        {
            let helper = &mut page.members[usize::from(role_slot(&object.digest, role))];
            helper.checked += 1;
            helper.read_bytes += object.piece();
        }
    }
    if kind != Kind::Unexamined {
        let m = &mut page.members[usize::from(slot)];
        m.repaired = u64::from(kind != Kind::Missing);
        m.created = 1 - m.repaired;
        m.written_bytes = if reflink.cloned_files == 1 {
            patched
        } else {
            bytes
        };
        m.readback_bytes = bytes;
    }
    Ok(Shape {
        kind,
        extent: extent as u64,
        slot,
        pieces: count,
        damaged,
        file_bytes: bytes,
        reflink,
        page,
    })
}

pub(super) fn damaged_sweep(
    objects: &[Object],
    sheet: &Sheet,
    capability: Capability,
    passes: u64,
    returning: bool,
) -> Result<(Charge, Reflink), GoalError> {
    let (extent, slot) = file(sheet, returning.then_some(HELD))?;
    let at = usize::from(slot);
    let first = pieces(objects, &sheet.counts, extent, slot)?[0];
    let bytes = sheet.bytes[extent][at];
    let stats = Reflink::expected(capability, bytes, 1, first.length);
    let mut expected = if returning {
        let mut charge = charge::charge(objects, WIDTH, Sweep::Returned { returned: HELD })?;
        let obj = &objects[first.range as usize];
        let [initial, second] = helpers(obj, first.role, None);
        let helper = &mut charge.members[usize::from(role_slot(&obj.digest, second))];
        helper.checked += 1;
        helper.read_bytes += first.length;
        charge.pair_rejections = rejected(first.role, initial);
        charge.pair_checks += charge.pair_rejections;
        charge.members[at].damaged = 1;
        charge.members[at].repaired = 1;
        charge.members[at].readback_bytes = bytes;
        charge
    } else {
        charge::charge(
            objects,
            WIDTH,
            Sweep::Healthy {
                sweeps: passes,
                damage: Some((extent, at)),
            },
        )?
    };
    expected.members[at].written_bytes = if stats.cloned_files == 1 {
        first.length
    } else {
        bytes
    };
    Ok((expected, stats))
}

fn billed(work: &Work, expected: Charge) -> Result<(), GoalError> {
    let units = expected.scanned_ranges / RANGES * RANGES.div_ceil(WIDTH);
    ensure(
        expected.agrees(work)
            && work.max_work_us <= work.work_us
            && u128::from(work.work_us) <= u128::from(units) * u128::from(work.max_work_us),
        "scrub work disagrees with the derived physical units",
    )
}

pub(crate) fn sweep(
    store: [u8; 16],
    objects: &[Object],
    sheet: &Sheet,
    capability: Capability,
    reading: &Reading,
    phase: Phase,
) -> Result<(), GoalError> {
    let s = &reading.status;
    s.bound(store)?;
    s.check_cursors()?;
    s.check_phase()?;
    ensure(
        s.phase == phase
            && s.interval_ms == Some(INTERVAL_MS)
            && s.external_bytes == objects.iter().map(|o| o.length).sum::<u64>()
            && [
                s.head,
                s.external_through,
                s.external_ranges,
                s.target_through,
                s.target_ranges,
                s.through,
                s.ranges,
            ]
            .into_iter()
            .all(|n| n == RANGES),
        "scrub identifies another phase or prefix",
    )?;
    if phase == Phase::Scanning {
        let (charge, stats) = damaged_sweep(objects, sheet, capability, s.passes, false)?;
        ensure(
            s.held_group.is_none()
                && s.verified_through == RANGES
                && s.verified_ranges == RANGES
                && s.return_work.zero()
                && reading.work == stats
                && reading.return_work.zero(),
            "live repair did not prove a complete sweep",
        )?;
        return billed(&s.work, charge);
    }
    ensure(
        s.held_group == Some(HELD) && reading.work.zero(),
        "wrong held group or clone credit",
    )?;
    billed(
        &s.work,
        charge::charge(
            objects,
            WIDTH,
            Sweep::Withheld {
                withheld: HELD,
                emptied: EMPTIED,
            },
        )?,
    )?;
    if phase == Phase::Waiting {
        return ensure(reading.return_work.zero(), "premature return credit");
    }
    let (charge, stats) = damaged_sweep(objects, sheet, capability, 1, true)?;
    ensure(
        phase == Phase::Complete && reading.return_work == stats,
        "wrong returned repair",
    )?;
    billed(&s.return_work, charge)
}
