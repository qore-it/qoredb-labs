//! Bill the sweep that repairs one same-length damaged packed lane file.
use super::*;

/// Slot, lane and container ordinal of one packed lane file path.
fn split(path: &Path) -> Result<(usize, usize, u64)> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| invalid("invalid packed lane file name"))?;
    let hex = name
        .strip_suffix(".qpc")
        .ok_or_else(|| invalid("packed lane file is not a container row"))?;
    ensure(
        hex.len() == 16 && hex.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid packed container ordinal",
    )?;
    let after =
        u64::from_str_radix(hex, 16).map_err(|_| invalid("invalid packed container ordinal"))?;
    let lane = path
        .parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("lane-"))
        .and_then(|lane| lane.parse::<usize>().ok())
        .ok_or_else(|| invalid("invalid packed lane directory"))?;
    let slot = path
        .parent()
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("slot-"))
        .and_then(|slot| slot.parse::<usize>().ok())
        .filter(|slot| *slot < SLOTS)
        .ok_or_else(|| invalid("invalid packed slot directory"))?;
    Ok((slot, lane, after))
}

/// The container holding the ranges that start at `after`.
fn container(layout: &Layout, packed: &Packed, after: u64) -> Result<usize> {
    let mut found = None;
    for (index, span) in packed.packs.iter().enumerate() {
        let prior = count(layout.first[span.start], "prior ranges")?;
        if mul(THROUGH, prior, "container ordinal")? == after {
            ensure(found.is_none(), "duplicate container ordinal")?;
            found = Some(index);
        }
    }
    found.ok_or_else(|| invalid("packed lane file is outside the containers"))
}

/// Position in the packed slot file of the lane file's first byte.
fn first(
    layout: &Layout,
    packed: &Packed,
    lanes: usize,
    contiguous: bool,
    pack: usize,
    slot: usize,
    lane: usize,
) -> Result<u64> {
    ensure(
        (lane as u64) < packed.lengths[pack][slot],
        "empty packed lane file",
    )?;
    if !contiguous {
        return Ok(lane as u64);
    }
    for extent in packed.packs[pack].clone() {
        for range in layout.ranges(extent) {
            if layout.target(range, slot / 2)? != slot {
                continue;
            }
            let offset = add(
                packed.start[extent][slot],
                layout.prior[range][slot],
                "lane piece",
            )?;
            let (counts, starts) = segments(offset, layout.row[range], lanes);
            if counts[lane] > 0 {
                return add(offset, starts[lane], "lane start");
            }
        }
    }
    Err(invalid("empty packed lane file"))
}

/// The original extent whose slot file contains packed position `at`.
fn owner(layout: &Layout, packed: &Packed, pack: usize, slot: usize, at: u64) -> Result<usize> {
    for extent in packed.packs[pack].clone() {
        let base = packed.start[extent][slot];
        let piece = layout.piece[extent][slot];
        if piece > 0 && at >= base && at < base + piece {
            return Ok(extent);
        }
    }
    Err(invalid("packed lane file is outside its container"))
}

pub(super) fn bill(
    layout: &Layout,
    packed: &Packed,
    shape: &shape::Shape,
    lanes: usize,
    contiguous: bool,
    path: &Path,
    reflink: Option<bool>,
) -> Result<Value> {
    ensure(matches!(lanes, 1 | 4 | 8), "lanes are one, four or eight")?;
    let (slot, lane, after) = split(path)?;
    ensure(lane < lanes, "lane outside the container width")?;
    let bytes = shape
        .files
        .get(path)
        .ok_or_else(|| invalid("unverified packed lane file"))?;
    let pack = container(layout, packed, after)?;
    let span = packed.packs[pack].clone();
    let length = packed.lengths[pack][slot];
    ensure(
        part(length, lanes, lane) == bytes.len() as u64 && !bytes.is_empty(),
        "packed lane file differs from the container",
    )?;
    let start = first(layout, packed, lanes, contiguous, pack, slot, lane)?;
    let extent = owner(layout, packed, pack, slot, start)?;
    let target = slot / 2;
    let held = (target + 1) % GROUPS;
    let mut links = [[0u64; SLOTS]; SLOTS];
    let mut donor = 0u64;
    let mut reads = 0u64;
    let mut rebuilt = 0u64;
    let mask = ((1u16 << lanes) - 1) as u8;
    for range in layout.ranges(extent) {
        if layout.target(range, target)? != slot {
            continue;
        }
        let (volume, calls, written, _) = repair(
            View {
                layout,
                packed,
                lanes,
                contiguous,
            },
            range,
            slot,
            held,
            mask,
            &mut links,
        )?;
        donor = add(donor, volume, "donor bytes")?;
        reads = add(reads, calls, "donor reads")?;
        rebuilt = add(rebuilt, written, "written bytes")?;
    }
    ensure(rebuilt > 0, "empty original slot file")?;
    let depth = count(layout.counts.len(), "extent count")?
        .next_power_of_two()
        .ilog2() as u64;
    let mut checked_files = 0u64;
    let mut checked_parts = 0u64;
    let mut ranges = 0u64;
    let mut directory = 0u64;
    let mut unit = 0u64;
    for extent in span.clone() {
        let extent_ranges = count(layout.counts[extent], "extent ranges")?;
        ranges = add(ranges, extent_ranges, "container ranges")?;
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
    for slot in [2 * target, 2 * target + 1] {
        let length = packed.lengths[pack][slot];
        unit = add(unit, length, "target unit")?;
        for lane in 0..lanes {
            if part(length, lanes, lane) > 0 {
                checked_parts = add(checked_parts, 1, "target parts")?;
            }
        }
    }
    let written = if reflink == Some(true) {
        1
    } else {
        bytes.len() as u64
    };
    let readback = bytes.len() as u64;
    let record = mul(PROOF, ranges, "record bytes")?;
    let io = add(
        unit,
        add(
            donor,
            add(written, readback, "turn writes")?,
            "turn reconstruction",
        )?,
        "turn reads",
    )?;
    let peak = add(add(record, directory, "turn directory")?, io, "turn bytes")?;
    let prior = count(layout.first[span.start], "prior ranges")?;
    let mut value = json!({
        "target": target,
        "held": held,
        "lanes": lanes,
        "through": mul(THROUGH, add(prior, ranges, "container ranges")?, "container through")?,
        "ranges": ranges,
        "extents": span.end - span.start,
        "complete": span.end == layout.counts.len(),
        "record_bytes": record,
        "checked_files": checked_files,
        "checked_parts": checked_parts,
        "missing_parts": 0,
        "damaged_parts": 1,
        "created": 0,
        "repaired": 1,
        "target_read_bytes": unit,
        "donor_reads": reads,
        "donor_bytes": donor,
        "written_bytes": written,
        "readback_bytes": readback,
        "links": links,
        "max_unit_bytes": unit,
        "peak_turn_bytes": peak
    });
    if let Some(patched) = reflink {
        let (cloned, cloned_bytes, pieces, patched_bytes, fallback) = if patched {
            (1u64, readback, 1u64, 1u64, 0u64)
        } else {
            (0u64, 0u64, 0u64, 0u64, 1u64)
        };
        value["reflink"] = json!({
            "cloned_files": cloned,
            "cloned_bytes": cloned_bytes,
            "patched_pieces": pieces,
            "patched_bytes": patched_bytes,
            "fallback_files": fallback,
            "fallback_bytes": fallback * readback
        });
    }
    Ok(value)
}
