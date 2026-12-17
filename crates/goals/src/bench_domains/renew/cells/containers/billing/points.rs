//! Point fan-out and cold-open lane requests inside packed containers.
use super::*;

pub(super) struct Task {
    pub(super) base: usize,
    pub(super) offset: u64,
    pub(super) size: u64,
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

pub(super) fn tasks(arm: &Arm<'_>) -> Result<Vec<Task>> {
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

pub(super) fn fanout_at(
    layout: &Layout,
    packed: &Packed,
    tasks: &[Task],
    lanes: usize,
    contiguous: bool,
    held: Option<usize>,
) -> Result<Value> {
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
        let row = layout.row[task.base];
        let low = task.offset / 2;
        let high = add(task.offset, task.size, "point end")?.div_ceil(2);
        ensure(
            high > low && high <= row,
            "point span is outside its stored row",
        )?;
        let mut chosen = 0usize;
        let extent = layout.unit[task.base];
        for &slot in &layout.roles[task.base] {
            if Some(slot / 2) == held {
                continue;
            }
            let start = add(
                packed.start[extent][slot],
                layout.prior[task.base][slot],
                "point span",
            )?;
            if contiguous {
                let (sizes, origins) = segments(start, row, lanes);
                for lane in 0..lanes {
                    let hit = overlap(low, high, origins[lane], origins[lane] + sizes[lane]);
                    if hit > 0 {
                        reads = add(reads, 1, "point reads")?;
                        lane_bytes[lane] = add(lane_bytes[lane], hit, "lane bytes")?;
                    }
                }
            } else {
                let (parts, read) = split(add(start, low, "point span")?, high - low, lanes)?;
                reads = add(reads, read, "point reads")?;
                for (lane, part) in parts[..lanes].iter().enumerate() {
                    lane_bytes[lane] = add(lane_bytes[lane], *part, "lane bytes")?;
                }
            }
            bytes = add(bytes, high - low, "point bytes")?;
            chosen += 1;
            if chosen == 2 {
                break;
            }
        }
        ensure(chosen == 2, "point pass lacks two available roles")?;
    }
    Ok(json!({"reads":reads,"read_bytes":bytes,"lane_bytes":lane_bytes}))
}

pub(super) fn cold_at(
    layout: &Layout,
    packed: &Packed,
    lanes: usize,
    contiguous: bool,
    held: Option<usize>,
    loss: Option<(usize, u8)>,
) -> Result<Value> {
    ensure(matches!(lanes, 1 | 4 | 8), "lanes are one, four or eight")?;
    if let Some(held) = held {
        ensure(held < GROUPS, "invalid held group")?;
    }
    if let Some((target, mask)) = loss {
        ensure(target < GROUPS, "invalid target group")?;
        ensure(
            mask == 0 || (u16::from(mask) < (1u16 << lanes) && masks(lanes).contains(&mask)),
            "mask is outside the accepted lane failures",
        )?;
    }
    let mut bytes = [0u64; SLOTS];
    let mut reads = 0u64;
    let last = layout.roles.len() - 1;
    for i in [0, last] {
        let mut taken = 0;
        for &slot in &layout.roles[i] {
            if Some(slot / 2) == held {
                continue;
            }
            let offset = add(
                packed.start[layout.unit[i]][slot],
                layout.prior[i][slot],
                "cold piece",
            )?;
            let size = layout.row[i];
            ensure(
                size >= lanes as u64,
                "boundary too small for failure schedule",
            )?;
            let (counts, _) = segments(offset, size, lanes);
            let mut hit = true;
            for (lane, total) in bytes.iter_mut().enumerate().take(lanes) {
                if loss
                    .is_some_and(|(target, mask)| target == slot / 2 && mask & (1u8 << lane) != 0)
                {
                    hit = false;
                    break;
                }
                // A whole range has the same per-lane counts in both layouts.
                let piece = if contiguous {
                    counts[lane]
                } else {
                    residue(offset, size, lanes, lane)
                };
                *total = add(*total, piece, "cold lane bytes")?;
                reads = add(reads, 1, "cold reads")?;
            }
            taken += usize::from(hit);
            if taken == 2 {
                break;
            }
        }
        ensure(taken == 2, "incomplete cell opening")?;
    }
    Ok(json!({"lane_bytes":bytes,"read_bytes":bytes.iter().sum::<u64>(),"reads":reads}))
}
