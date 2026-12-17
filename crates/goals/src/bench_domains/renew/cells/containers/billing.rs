//! Independent packed-container recovery, point and cold-open billing.
use super::*;

#[path = "billing/damage.rs"]
mod damage;
#[path = "billing/inventory.rs"]
mod inventory;
mod pages;
#[path = "billing/points.rs"]
mod points;
pub(super) use pages::pressure;

use inventory::{Layout, Packed};
use points::{cold_at, fanout_at};

#[cfg(test)]
#[path = "billing/tests.rs"]
mod tests;

const GROUPS: usize = 4;
const SLOTS: usize = 8;
const PROOF: u64 = 408;
const THROUGH: u64 = 6;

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

/// Bytes of lane `lane` in a slot file of `length` bytes numbered from zero.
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

/// Per-lane counts at `offset` and the consecutive starts they occupy.
fn segments(offset: u64, length: u64, lanes: usize) -> ([u64; SLOTS], [u64; SLOTS]) {
    let mut counts = [0u64; SLOTS];
    let mut starts = [0u64; SLOTS];
    let mut total = 0u64;
    for lane in 0..lanes {
        counts[lane] = residue(offset, length, lanes, lane);
        starts[lane] = total;
        total += counts[lane];
    }
    (counts, starts)
}

fn overlap(low: u64, high: u64, start: u64, end: u64) -> u64 {
    high.min(end).saturating_sub(low.max(start))
}

/// Per-lane bytes and physical reads for one outward-rounded span.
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
fn masks(lanes: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let full = (1u16 << lanes) - 1;
    for value in 1..=full {
        if value.count_ones() <= 2 || value == full {
            out.push(value as u8);
        }
    }
    out
}

/// Cross-check the container's own lane and route totals.
fn verify(layout: &Layout, packed: &Packed, shape: &shape::Shape, lanes: usize) -> Result<()> {
    ensure(matches!(lanes, 1 | 4 | 8), "lanes are one, four or eight")?;
    let extents = count(layout.counts.len(), "extent count")?;
    let depth = extents.next_power_of_two().ilog2() as u64;
    let address = add(120, mul(32, depth, "address depth")?, "packed address")?;
    ensure(
        shape.row_bytes == mul(extents, address, "packed routes")?,
        "packed route bytes differ from the verified extents",
    )?;
    for (slot, cells) in shape.slot_bytes.iter().enumerate() {
        for (lane, &given) in cells.iter().enumerate().take(lanes) {
            let mut total = 0u64;
            for lengths in &packed.lengths {
                total = add(total, part(lengths[slot], lanes, lane), "packed lane bytes")?;
            }
            ensure(
                total == given,
                "packed lane bytes differ from the container",
            )?;
        }
    }
    Ok(())
}

fn billing(
    layout: &Layout,
    packed: &Packed,
    lanes: usize,
    contiguous: bool,
    target: usize,
    held: usize,
    mask: u8,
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
    let depth = count(layout.counts.len(), "extent count")?
        .next_power_of_two()
        .ilog2() as u64;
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
    for (index, span) in packed.packs.iter().enumerate() {
        let mut span_ranges = 0u64;
        let mut directory = 0u64;
        for extent in span.start..span.end {
            let extent_ranges = count(layout.counts[extent], "extent ranges")?;
            span_ranges = add(span_ranges, extent_ranges, "sweep ranges")?;
            let occupied = layout.piece[extent]
                .iter()
                .filter(|used| **used > 0)
                .count();
            let route = add(
                add(132, mul(5, extent_ranges, "route ranges")?, "route bytes")?,
                mul(32, depth, "route depth")?,
                "route bytes",
            )?;
            let witness = add(
                40,
                mul(32, count(occupied, "extent files")?, "witness bytes")?,
                "witness bytes",
            )?;
            let address = add(120, mul(32, depth, "address depth")?, "packed address")?;
            directory = add(
                directory,
                add(add(route, witness, "directory")?, address, "directory")?,
                "directory",
            )?;
            for slot in [2 * target, 2 * target + 1] {
                if layout.piece[extent][slot] > 0 {
                    checked_files = add(checked_files, 1, "target files")?;
                }
            }
        }
        ranges = add(ranges, span_ranges, "sweep ranges")?;
        let record = mul(PROOF, span_ranges, "record bytes")?;
        let mut read = 0u64;
        for slot in [2 * target, 2 * target + 1] {
            let length = packed.lengths[index][slot];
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
        let (donor, wrote, back, reads) = rebuild(
            View {
                layout,
                packed,
                lanes,
                contiguous,
            },
            target,
            held,
            mask,
            span.start..span.end,
            &mut links,
        )?;
        donor_bytes = add(donor_bytes, donor, "donor bytes")?;
        donor_reads = add(donor_reads, reads, "donor reads")?;
        written = add(written, wrote, "written bytes")?;
        readback = add(readback, back, "readback bytes")?;
        target_read = add(target_read, read, "target reads")?;
        let unit = add(
            packed.lengths[index][2 * target],
            packed.lengths[index][2 * target + 1],
            "target unit",
        )?;
        max_unit = max_unit.max(unit);
        let io = add(
            add(read, donor, "turn reads")?,
            add(wrote, back, "turn writes")?,
            "turn io",
        )?;
        peak = peak.max(add(
            add(record, directory, "turn directory")?,
            io,
            "turn bytes",
        )?);
    }
    Ok(json!({
        "target": target,
        "held": held,
        "lanes": lanes,
        "through": mul(THROUGH, ranges, "range through")?,
        "ranges": ranges,
        "extents": layout.counts.len(),
        "complete": true,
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

#[derive(Clone, Copy)]
struct View<'a> {
    layout: &'a Layout,
    packed: &'a Packed,
    lanes: usize,
    contiguous: bool,
}

fn rebuild(
    view: View<'_>,
    target: usize,
    held: usize,
    mask: u8,
    span: std::ops::Range<usize>,
    links: &mut [[u64; SLOTS]; SLOTS],
) -> Result<(u64, u64, u64, u64)> {
    let mut donor = 0u64;
    let mut wrote = 0u64;
    let mut back = 0u64;
    let mut reads = 0u64;
    for extent in span {
        for range in view.layout.ranges(extent) {
            let dst = view.layout.target(range, target)?;
            let (bytes, calls, written, staged) = repair(view, range, dst, held, mask, links)?;
            donor = add(donor, bytes, "donor bytes")?;
            reads = add(reads, calls, "donor reads")?;
            wrote = add(wrote, written, "written bytes")?;
            back = add(back, staged, "readback bytes")?;
        }
    }
    Ok((donor, wrote, back, reads))
}

/// Donor bytes, donor reads, written and staged bytes for one range's lanes.
fn repair(
    view: View<'_>,
    range: usize,
    dst: usize,
    held: usize,
    mask: u8,
    links: &mut [[u64; SLOTS]; SLOTS],
) -> Result<(u64, u64, u64, u64)> {
    let View {
        layout,
        packed,
        lanes,
        contiguous,
    } = view;
    let target = dst / 2;
    let length = layout.row[range];
    let extent = layout.unit[range];
    let target_lanes = segments(
        add(
            packed.start[extent][dst],
            layout.prior[range][dst],
            "target piece",
        )?,
        length,
        lanes,
    );
    let mut donors = [0usize; GROUPS - 2];
    let mut at = 0;
    for group in 0..GROUPS {
        if group == target || group == held {
            continue;
        }
        donors[at] = layout.target(range, group)?;
        at += 1;
    }
    ensure(at == GROUPS - 2, "wrong donor count")?;
    let mut donor_lanes = [([0u64; SLOTS], [0u64; SLOTS]); GROUPS - 2];
    for (entry, &src) in donor_lanes.iter_mut().zip(donors.iter()) {
        *entry = segments(
            add(
                packed.start[extent][src],
                layout.prior[range][src],
                "donor piece",
            )?,
            length,
            lanes,
        );
    }
    let mut donor = 0u64;
    let mut wrote = 0u64;
    let mut back = 0u64;
    let mut reads = 0u64;
    for lane in 0..lanes {
        let bytes = target_lanes.0[lane];
        if bytes == 0 || mask & (1u8 << lane) == 0 {
            continue;
        }
        wrote = add(wrote, bytes, "written bytes")?;
        back = add(back, bytes, "readback bytes")?;
        let low = target_lanes.1[lane];
        let high = low + bytes;
        for (&src, &(sizes, origins)) in donors.iter().zip(donor_lanes.iter()) {
            if contiguous {
                for (&size, &origin) in sizes[..lanes].iter().zip(origins[..lanes].iter()) {
                    let hit = overlap(low, high, origin, origin + size);
                    if hit > 0 {
                        donor = add(donor, hit, "donor bytes")?;
                        reads = add(reads, 1, "donor reads")?;
                        links[src][dst] = add(links[src][dst], hit, "directed link")?;
                    }
                }
            } else {
                donor = add(donor, bytes, "donor bytes")?;
                reads = add(reads, 1, "donor reads")?;
                links[src][dst] = add(links[src][dst], bytes, "directed link")?;
            }
        }
    }
    Ok((donor, reads, wrote, back))
}

/// Bill one packed sweep of the whole history under one lane loss.
pub(super) fn expected(
    a: &Arm<'_>,
    shape: &shape::Shape,
    lanes: usize,
    contiguous: bool,
    target: usize,
    held: usize,
    mask: u8,
) -> Result<Value> {
    let layout = Layout::from_arm(a)?;
    let packed = Packed::from(&layout, shape)?;
    verify(&layout, &packed, shape, lanes)?;
    billing(&layout, &packed, lanes, contiguous, target, held, mask)
}

/// Physical reads and bytes for one point per frame and anchor.
pub(super) fn fanout(
    a: &Arm<'_>,
    shape: &shape::Shape,
    lanes: usize,
    contiguous: bool,
    held: Option<usize>,
) -> Result<Value> {
    let layout = Layout::from_arm(a)?;
    let packed = Packed::from(&layout, shape)?;
    verify(&layout, &packed, shape, lanes)?;
    let tasks = points::tasks(a)?;
    fanout_at(&layout, &packed, &tasks, lanes, contiguous, held)
}

/// First and last whole range, charged in ascending physical lane order.
pub(super) fn cold(
    a: &Arm<'_>,
    shape: &shape::Shape,
    lanes: usize,
    contiguous: bool,
    held: Option<usize>,
    loss: Option<(usize, u8)>,
) -> Result<Value> {
    let layout = Layout::from_arm(a)?;
    let packed = Packed::from(&layout, shape)?;
    verify(&layout, &packed, shape, lanes)?;
    cold_at(&layout, &packed, lanes, contiguous, held, loss)
}

/// Bill the sweep that repairs one same-length damaged packed lane file.
pub(super) fn damage(
    a: &Arm<'_>,
    shape: &shape::Shape,
    lanes: usize,
    contiguous: bool,
    path: &Path,
    reflink: Option<bool>,
) -> Result<Value> {
    let layout = Layout::from_arm(a)?;
    let packed = Packed::from(&layout, shape)?;
    verify(&layout, &packed, shape, lanes)?;
    damage::bill(&layout, &packed, shape, lanes, contiguous, path, reflink)
}
