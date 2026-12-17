//! Independent lane-split recovery and point fan-out charges.
use super::*;

const GROUPS: usize = 4;
const SLOTS: usize = 8;
const PROOF: u64 = 408;
const THROUGH: u64 = 6;

#[cfg(test)]
#[path = "oracle/tests.rs"]
mod tests;

fn add(left: u64, right: u64, what: &str) -> Result<u64> {
    left.checked_add(right)
        .ok_or_else(|| invalid(&format!("{what} overflow")))
}

fn mul(left: u64, right: u64, what: &str) -> Result<u64> {
    left.checked_mul(right)
        .ok_or_else(|| invalid(&format!("{what} overflow")))
}

fn count(value: usize, what: &str) -> Result<u64> {
    u64::try_from(value).map_err(|_| invalid(&format!("{what} overflow")))
}

/// Bytes of lane `lane` in a slot file of `length` bytes.
fn part(length: u64, lanes: usize, lane: usize) -> u64 {
    let lane = lane as u64;
    if lane >= length {
        0
    } else {
        (length - lane).div_ceil(lanes as u64)
    }
}

/// Bytes at positions congruent to `lane` in `[offset, offset + length)`.
fn residue(offset: u64, length: u64, lanes: usize, lane: usize) -> u64 {
    let lanes = lanes as u64;
    let lane = lane as u64;
    let delta = (lane + lanes - offset % lanes) % lanes;
    if delta >= length {
        0
    } else {
        (length - delta).div_ceil(lanes)
    }
}

/// Per-lane bytes and physical reads for one outward-rounded slot span.
fn split(offset: u64, length: u64, lanes: usize) -> Result<([u64; SLOTS], u64)> {
    let mut parts = [0u64; SLOTS];
    let mut total = 0u64;
    for (lane, part) in parts[..lanes].iter_mut().enumerate() {
        *part = residue(offset, length, lanes, lane);
        total = add(total, *part, "lane span")?;
    }
    ensure(total == length, "lane parts do not cover the selected span")?;
    let reads = parts[..lanes].iter().filter(|part| **part > 0).count() as u64;
    ensure(
        length == 0 || reads == length.min(lanes as u64),
        "lane span needs the wrong number of reads",
    )?;
    Ok((parts, reads))
}

/// Every accepted lane mask: up to two absent devices plus the full control.
pub(super) fn masks(lanes: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let full = (1u16 << lanes) - 1;
    for value in 1..=full {
        if value.count_ones() <= 2 || value == full {
            out.push(value as u8);
        }
    }
    out
}

struct Layout {
    roles: Vec<[usize; GROUPS]>,
    row: Vec<u64>,
    prior: Vec<[u64; SLOTS]>,
    slots: Vec<[u64; SLOTS]>,
    counts: Vec<usize>,
    first: Vec<usize>,
}

impl Layout {
    fn new(roles: &[Vec<usize>], lengths: &[u64], counts: &[usize]) -> Result<Self> {
        ensure(
            !counts.is_empty() && !lengths.is_empty() && roles.len() == lengths.len(),
            "invalid lane inventory",
        )?;
        let mut total = 0usize;
        for &count in counts {
            ensure(count > 0, "empty extent")?;
            total = total
                .checked_add(count)
                .ok_or_else(|| invalid("range count overflow"))?;
        }
        ensure(total == lengths.len(), "extent counts do not cover ranges")?;
        let mut row = Vec::with_capacity(lengths.len());
        for &length in lengths {
            ensure(length > 0, "empty target range")?;
            row.push(length.div_ceil(2));
        }
        let mut roles_out = Vec::with_capacity(roles.len());
        for (index, slots) in roles.iter().enumerate() {
            ensure(slots.len() == GROUPS, "a range needs one slot per group")?;
            let mut seen = [false; GROUPS];
            let mut fixed = [0usize; GROUPS];
            for (role, &slot) in slots.iter().enumerate() {
                ensure(slot < SLOTS, "slot outside the coded groups")?;
                let group = slot / 2;
                ensure(
                    group < GROUPS && !seen[group],
                    "a range assigns two slots to one group",
                )?;
                seen[group] = true;
                fixed[role] = slot;
            }
            ensure(seen.iter().all(|seen| *seen), "missing coded group")?;
            roles_out.push(fixed);
            ensure(row[index] > 0, "empty stored row")?;
        }
        let mut prior = vec![[0u64; SLOTS]; lengths.len()];
        let mut slots = Vec::with_capacity(counts.len());
        let mut first = Vec::with_capacity(counts.len());
        let mut at = 0usize;
        for &count in counts {
            first.push(at);
            let mut used = [0u64; SLOTS];
            for range in at..at + count {
                prior[range] = used;
                for &slot in &roles_out[range] {
                    used[slot] = add(used[slot], row[range], "slot extent")?;
                }
            }
            slots.push(used);
            at += count;
        }
        ensure(at == lengths.len(), "unclaimed ranges")?;
        Ok(Self {
            roles: roles_out,
            row,
            prior,
            slots,
            counts: counts.to_vec(),
            first,
        })
    }

    fn from_arm(arm: &Arm<'_>) -> Result<Self> {
        ensure(
            arm.groups == GROUPS,
            "independent lane billing is four groups",
        )?;
        let lengths: Vec<u64> = arm
            .plan
            .objects
            .iter()
            .map(|object| object.length)
            .collect();
        let layout = Self::new(&arm.plan.roles, &lengths, &arm.plan.counts)?;
        ensure(
            arm.plan.file_units.keys().eq(arm.plan.files.keys()),
            "coded file inventory is incomplete",
        )?;
        let mut seen = vec![[false; SLOTS]; layout.counts.len()];
        for (path, bytes) in &arm.plan.files {
            let slot = path
                .parent()
                .and_then(Path::to_str)
                .and_then(|parent| parent.strip_prefix("slot-"))
                .and_then(|slot| slot.parse::<usize>().ok())
                .filter(|slot| *slot < SLOTS)
                .ok_or_else(|| invalid("invalid coded slot path"))?;
            let extent = *arm
                .plan
                .file_units
                .get(path)
                .ok_or_else(|| invalid("unmapped coded file"))?;
            ensure(
                extent < layout.counts.len()
                    && !seen[extent][slot]
                    && layout.slots[extent][slot] == bytes.len() as u64,
                "coded files differ from the lane inventory",
            )?;
            seen[extent][slot] = true;
        }
        for (extent, slots) in layout.slots.iter().enumerate() {
            for (slot, &length) in slots.iter().enumerate() {
                ensure(
                    seen[extent][slot] == (length > 0),
                    "coded file occupancy differs from the lane inventory",
                )?;
            }
        }
        Ok(layout)
    }

    fn target(&self, range: usize, group: usize) -> Result<usize> {
        let slots = &self.roles[range];
        let mut found = None;
        for &slot in slots {
            if slot / 2 == group {
                ensure(found.is_none(), "two target slots in one range")?;
                found = Some(slot);
            }
        }
        found.ok_or_else(|| invalid("missing target slot"))
    }
}

fn billing(
    layout: &Layout,
    lanes: usize,
    target: usize,
    held: usize,
    mask: u8,
    units: usize,
) -> Result<Value> {
    ensure(matches!(lanes, 1 | 4 | 8), "lanes are one, four or eight")?;
    ensure(
        target < GROUPS && held < GROUPS && target != held,
        "invalid target or held group",
    )?;
    ensure(
        mask == 0 || (u16::from(mask) < (1u16 << lanes) && masks(lanes).contains(&mask)),
        "mask is outside the accepted lane failures",
    )?;
    ensure(
        units > 0 && units <= layout.counts.len(),
        "sweep is outside the sealed extents",
    )?;
    let depth = layout.counts.len().next_power_of_two().ilog2() as u64;
    let mut checked_files = 0u64;
    let mut checked_parts = 0u64;
    let mut missing_parts = 0u64;
    let mut target_read = 0u64;
    let mut donor_reads = 0u64;
    let mut donor_bytes = 0u64;
    let mut written = 0u64;
    let mut readback = 0u64;
    let mut links = [[0u64; SLOTS]; SLOTS];
    let mut max_unit = 0u64;
    let mut peak = 0u64;
    let mut ranges = 0u64;
    for extent in 0..units {
        let span = layout.counts[extent];
        let start = layout.first[extent];
        ranges = add(ranges, count(span, "range count")?, "sweep ranges")?;
        let occupied = layout.slots[extent]
            .iter()
            .filter(|used| **used > 0)
            .count();
        let witness = add(
            40,
            mul(32, count(occupied, "extent files")?, "witness bytes")?,
            "witness bytes",
        )?;
        let route = add(
            add(132, mul(32, depth, "route depth")?, "route bytes")?,
            mul(5, count(span, "extent ranges")?, "route ranges")?,
            "route bytes",
        )?;
        let mut read = 0u64;
        let mut donor = 0u64;
        let mut wrote = 0u64;
        let mut back = 0u64;
        for group in [2 * target, 2 * target + 1] {
            let length = layout.slots[extent][group];
            if length == 0 {
                continue;
            }
            checked_files = add(checked_files, 1, "target files")?;
            for lane in 0..lanes {
                let bytes = part(length, lanes, lane);
                if bytes == 0 {
                    continue;
                }
                checked_parts = add(checked_parts, 1, "target parts")?;
                if mask & (1u8 << lane) != 0 {
                    missing_parts = add(missing_parts, 1, "missing parts")?;
                } else {
                    read = add(read, bytes, "target reads")?;
                }
            }
        }
        for range in start..start + span {
            let dst = layout.target(range, target)?;
            let offset = layout.prior[range][dst];
            let length = layout.row[range];
            let mut donors = [0usize; GROUPS - 2];
            let mut at = 0;
            for group in 0..GROUPS {
                if group == target || group == held {
                    continue;
                }
                let slot = layout.target(range, group)?;
                donors[at] = slot;
                at += 1;
            }
            ensure(at == GROUPS - 2, "wrong donor count")?;
            for lane in 0..lanes {
                if mask & (1u8 << lane) == 0 {
                    continue;
                }
                let symbols = residue(offset, length, lanes, lane);
                if symbols == 0 {
                    continue;
                }
                donor_reads = add(donor_reads, 2, "donor reads")?;
                let volume = mul(2, symbols, "donor bytes")?;
                donor = add(donor, volume, "donor bytes")?;
                wrote = add(wrote, symbols, "written bytes")?;
                back = add(back, symbols, "readback bytes")?;
                for &src in &donors {
                    links[src][dst] = add(links[src][dst], symbols, "directed link")?;
                }
            }
        }
        donor_bytes = add(donor_bytes, donor, "donor bytes")?;
        written = add(written, wrote, "written bytes")?;
        readback = add(readback, back, "readback bytes")?;
        target_read = add(target_read, read, "target reads")?;
        let unit = add(
            layout.slots[extent][2 * target],
            layout.slots[extent][2 * target + 1],
            "target unit",
        )?;
        max_unit = max_unit.max(unit);
        let turn = add(
            mul(PROOF, count(span, "extent ranges")?, "record bytes")?,
            add(
                add(route, witness, "turn body")?,
                add(
                    add(read, donor, "turn reads")?,
                    add(wrote, back, "turn writes")?,
                    "turn writes",
                )?,
                "turn body",
            )?,
            "turn bytes",
        )?;
        peak = peak.max(turn);
    }
    Ok(json!({
        "target": target,
        "held": held,
        "lanes": lanes,
        "through": mul(THROUGH, ranges, "range through")?,
        "ranges": ranges,
        "extents": units,
        "complete": units == layout.counts.len(),
        "record_bytes": mul(PROOF, ranges, "record bytes")?,
        "checked_files": checked_files,
        "checked_parts": checked_parts,
        "missing_parts": missing_parts,
        "damaged_parts": 0,
        "created": missing_parts,
        "repaired": 0,
        "target_read_bytes": target_read,
        "donor_reads": donor_reads,
        "donor_bytes": donor_bytes,
        "written_bytes": written,
        "readback_bytes": readback,
        "links": links,
        "max_unit_bytes": max_unit,
        "peak_turn_bytes": peak
    }))
}

/// Bill one lane-split recovery page against the first `units` extents.
pub(super) fn expected(
    arm: &Arm<'_>,
    lanes: usize,
    target: usize,
    held: usize,
    mask: u8,
    units: usize,
) -> Result<Value> {
    let layout = Layout::from_arm(arm)?;
    billing(&layout, lanes, target, held, mask, units)
}

struct Task {
    base: usize,
    offset: u64,
    size: u64,
}

fn task(inventory: &crate::bench_server::frame_inventory::Inventory, index: usize) -> Result<Task> {
    let base = index / 6;
    ensure(index < inventory.sizes.len(), "frame outside the inventory")?;
    let mut offset = 0u64;
    for (size, _) in &inventory.sizes[6 * base..index] {
        offset = add(offset, *size, "frame offset")?;
    }
    Ok(Task {
        base,
        offset,
        size: inventory.sizes[index].0,
    })
}

fn tasks(arm: &Arm<'_>) -> Result<Vec<Task>> {
    let inventory = &arm.run.subject.inventory;
    let ranges = arm.plan.objects.len();
    let frames = usize::try_from(mul(THROUGH, count(ranges, "frame count")?, "frames")?)
        .map_err(|_| invalid("frame count overflow"))?;
    ensure(
        inventory.frames.len() == inventory.sizes.len() && inventory.frames.len() == frames,
        "verified inventory frame count changed",
    )?;
    let mut out = Vec::with_capacity(inventory.frames.len() * 2);
    for (index, frame) in inventory.frames.iter().enumerate() {
        out.push(task(inventory, index)?);
        if let Some(anchor) = frame.anchor {
            let anchor = usize::try_from(anchor)
                .ok()
                .and_then(|anchor| anchor.checked_sub(1))
                .ok_or_else(|| invalid("invalid anchor ordinal"))?;
            ensure(
                anchor < index && anchor / 6 == index / 6,
                "anchor is not an earlier frame of the same range",
            )?;
            out.push(task(inventory, anchor)?);
        }
    }
    Ok(out)
}

fn fanout_at(layout: &Layout, tasks: &[Task], lanes: usize, held: Option<usize>) -> Result<Value> {
    ensure(matches!(lanes, 1 | 4 | 8), "lanes are one, four or eight")?;
    if let Some(held) = held {
        ensure(held < GROUPS, "invalid held group")?;
    }
    let mut reads = 0u64;
    let mut bytes = 0u64;
    let mut lane_bytes = [0u64; SLOTS];
    for task in tasks {
        ensure(
            task.base < layout.row.len() && task.size > 0,
            "point outside the sealed ranges",
        )?;
        let mut chosen = 0usize;
        for &slot in &layout.roles[task.base] {
            if Some(slot / 2) == held {
                continue;
            }
            let prior = layout.prior[task.base][slot];
            let start = add(prior, task.offset / 2, "point span")?;
            let end = add(
                prior,
                add(task.offset, task.size, "point end")?.div_ceil(2),
                "point span",
            )?;
            ensure(
                end > start && end <= add(prior, layout.row[task.base], "point row")?,
                "point span is outside its stored row",
            )?;
            let length = end - start;
            let (parts, read) = split(start, length, lanes)?;
            reads = add(reads, read, "point reads")?;
            bytes = add(bytes, length, "point bytes")?;
            for (lane, part) in parts[..lanes].iter().enumerate() {
                lane_bytes[lane] = add(lane_bytes[lane], *part, "lane bytes")?;
            }
            chosen += 1;
            if chosen == 2 {
                break;
            }
        }
        ensure(chosen == 2, "point pass lacks two available roles")?;
    }
    Ok(json!({"reads":reads,"read_bytes":bytes,"lane_bytes":lane_bytes}))
}

/// Physical reads and bytes for one point per frame and anchor.
pub(super) fn fanout(arm: &Arm<'_>, lanes: usize, held: Option<usize>) -> Result<Value> {
    let layout = Layout::from_arm(arm)?;
    let tasks = tasks(arm)?;
    fanout_at(&layout, &tasks, lanes, held)
}
