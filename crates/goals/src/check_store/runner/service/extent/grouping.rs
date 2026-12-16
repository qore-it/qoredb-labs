//! Physical verification of one grouped directory against the independent
//! digest control: every file name, byte, offset and parity.
use super::{Control, Fixture, RANGES, Result, Run, ensure, invalid, layout::Placed, tools};
use crate::bench_server::frame_inventory::{self, Inventory};
use crate::bench_server::protocol::StoreId;
use crate::check_store::extent::Sheet;
use std::collections::BTreeSet;
use std::path::Path;

pub(super) struct Grouped {
    pub names: u64,
}

/// The physical inventory of the original digest control, read independently
/// of the grouped directory it is compared with.
fn reference(control: &Control, store: [u8; 16]) -> Result<Inventory> {
    frame_inventory::inspect_code(Path::new(&control.dir), StoreId(store), RANGES as usize)
        .map_err(|error| invalid(&format!("the digest control inventory failed: {error}")))
}

pub(super) fn exercise(
    _run: &mut Run<'_>,
    f: &Fixture,
    control: &Control,
    placed: &Placed,
) -> Result<Grouped> {
    let width = placed.layout.width;
    let sheet = Sheet::derive(&control.objects, width)?;
    inspect(f, control, &sheet, &placed.dir)?;
    census(placed, &sheet)
}

pub(in crate::check_store::runner::service) fn inspect(
    f: &Fixture,
    control: &Control,
    sheet: &Sheet,
    dir: &str,
) -> Result<Inventory> {
    let counts: Vec<usize> = sheet.counts.iter().map(|count| *count as usize).collect();
    let see = reference(control, f.store)?;
    ensure(
        see.manifest_sha256 == control.manifest && see.object_bytes == control.object_bytes,
        "the digest control inventory disagrees with the v20 observation",
    )?;
    let expected = frame_inventory::extents::originals(&see);
    let grouped = frame_inventory::inspect_extents(
        Path::new(dir),
        StoreId(f.store),
        RANGES as usize,
        "digest",
        &[],
        &counts,
        &expected,
    )
    .map_err(|error| invalid(&format!("the grouped extent inventory failed: {error}")))?;
    ensure(
        grouped.manifest_sha256 == see.manifest_sha256
            && grouped.objects == see.objects
            && grouped.sizes == see.sizes
            && grouped.frames == see.frames
            && grouped.ranges == RANGES
            && grouped.transactions == RANGES
            && grouped.object_bytes == see.object_bytes
            && grouped.frame_bytes == see.frame_bytes
            && grouped.whole_bytes == see.whole_bytes
            && grouped.extent_counts == counts
            && grouped.code_mode.as_deref() == Some("digest"),
        "the grouped extents carry another object set, order or parity",
    )?;
    Ok(grouped)
}

fn census(placed: &Placed, sheet: &Sheet) -> Result<Grouped> {
    let mut walked = tools::Walk {
        slots: [0; 8],
        bytes: [0; 8],
    };
    let mut names = 0;
    for slot in 0..8u8 {
        let found: BTreeSet<String> = tools::names(&placed.dir, slot)?.into_iter().collect();
        let mut expected_files = 0;
        let mut bytes = 0;
        for (extent, row) in sheet.pieces.iter().enumerate() {
            if row[usize::from(slot)] > 0 {
                expected_files += 1;
                bytes += sheet.bytes[extent][usize::from(slot)];
            }
        }
        ensure(
            found.len() as u64 == expected_files,
            &format!(
                "slot {slot} holds {} files instead of {expected_files}",
                found.len()
            ),
        )?;
        names += found.len() as u64;
        walked.slots[usize::from(slot)] = found.len() as u64;
        walked.bytes[usize::from(slot)] = bytes;
    }
    ensure(
        names == placed.layout.files && placed.names == names,
        "the grouped files do not name every reported file",
    )?;
    ensure(
        walked.bytes.iter().sum::<u64>() == placed.layout.coded_bytes,
        "the derived extent bytes are not the reported coded bytes",
    )?;
    let runtime = tools::walk(&placed.dir)?;
    ensure(
        runtime.slots == walked.slots && runtime.bytes == walked.bytes,
        "the walked slot files or bytes disagree with the derived extents",
    )?;
    Ok(Grouped { names })
}
