//! Single-leaf pivot/residual pack and right/left carry rules.
use super::derive::UseStats;
use super::format::{B, Leaf, Pivot, Result, Slot, need};

pub(super) fn max_residual(leaf: &Leaf) -> Result<(usize, Slot)> {
    let mut out: Option<(usize, Slot)> = None;
    for (i, entry) in leaf.residuals.iter().enumerate() {
        if let Some(slot) = entry
            && out.is_none_or(|(_, best)| slot.suffix > best.suffix)
        {
            out = Some((i, *slot));
        }
    }
    out.ok_or("no residual")
}

pub(super) fn min_residual(leaf: &Leaf) -> Result<(usize, Slot)> {
    let mut out: Option<(usize, Slot)> = None;
    for (i, entry) in leaf.residuals.iter().enumerate() {
        if let Some(slot) = entry
            && out.is_none_or(|(_, best)| slot.suffix < best.suffix)
        {
            out = Some((i, *slot));
        }
    }
    out.ok_or("no residual")
}

pub(super) fn insert_partial(leaf: &mut Leaf, slot: Slot) -> Result<()> {
    need(leaf.count() < B, "partial full")?;
    let at = leaf
        .residuals
        .iter()
        .position(Option::is_none)
        .ok_or("no vacancy")?;
    if slot.suffix < leaf.pivot.suffix {
        let old = leaf.pivot;
        leaf.pivot = Pivot {
            suffix: slot.suffix,
            ordinal: slot.ordinal,
        };
        leaf.residuals[at] = Some(Slot {
            suffix: old.suffix,
            ordinal: old.ordinal,
        });
    } else {
        need(slot.suffix != leaf.pivot.suffix, "duplicate-member")?;
        leaf.residuals[at] = Some(slot);
    }
    leaf.validate()
}

pub(super) fn right_full(leaf: &mut Leaf, carry: Slot, stats: &mut UseStats) -> Result<Slot> {
    let (at, max) = max_residual(leaf)?;
    if carry.suffix > max.suffix {
        stats.pass_incoming += 1;
        return Ok(carry);
    }
    if carry.suffix == max.suffix {
        return Err("duplicate-member");
    }
    if carry.suffix < leaf.pivot.suffix {
        let old = leaf.pivot;
        leaf.pivot = Pivot {
            suffix: carry.suffix,
            ordinal: carry.ordinal,
        };
        leaf.residuals[at] = Some(Slot {
            suffix: old.suffix,
            ordinal: old.ordinal,
        });
    } else {
        leaf.residuals[at] = Some(carry);
    }
    leaf.validate()?;
    stats.carry_right += 1;
    stats.moves += 1;
    Ok(max)
}

pub(super) fn left_full(leaf: &mut Leaf, carry: Slot, stats: &mut UseStats) -> Result<Slot> {
    if carry.suffix < leaf.pivot.suffix {
        stats.pass_incoming += 1;
        return Ok(carry);
    }
    if carry.suffix == leaf.pivot.suffix {
        return Err("duplicate-member");
    }
    let old = leaf.pivot;
    let (at, min) = min_residual(leaf)?;
    if carry.suffix < min.suffix {
        leaf.pivot = Pivot {
            suffix: carry.suffix,
            ordinal: carry.ordinal,
        };
    } else {
        leaf.pivot = Pivot {
            suffix: min.suffix,
            ordinal: min.ordinal,
        };
        leaf.residuals[at] = Some(carry);
    }
    leaf.validate()?;
    stats.carry_left += 1;
    stats.moves += 1;
    Ok(Slot {
        suffix: old.suffix,
        ordinal: old.ordinal,
    })
}
