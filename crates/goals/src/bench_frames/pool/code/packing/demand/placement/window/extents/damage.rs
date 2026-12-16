//! Apply the same one-byte fault to the worst-amplified logical piece on both layouts.
use super::*;
use crate::bench_frames::pool::code::recovery::Member;

#[derive(Clone, Copy)]
pub(super) struct Victim {
    pub(super) index: usize,
    role: usize,
    pub(super) slot: usize,
    offset: usize,
    length: u64,
    pub(super) extent: usize,
}

pub(super) fn worst(inv: &Inventory) -> Result<Victim> {
    let items = model::objects(inv)?;
    let mut best = None;
    let (mut num, mut den) = (0, 1);
    for (extent, g) in media::groups(inv)?.iter().enumerate() {
        let mut offsets = [0usize; 8];
        for (index, item) in items.iter().enumerate().skip(g.first).take(g.count) {
            let piece = item.bytes.div_ceil(2);
            for (role, slot) in roles(item).into_iter().enumerate() {
                if g.lengths[slot] * den > num * piece {
                    best = Some(Victim {
                        index,
                        role,
                        slot,
                        offset: offsets[slot],
                        length: g.lengths[slot],
                        extent,
                    });
                    num = g.lengths[slot];
                    den = piece;
                }
                offsets[slot] += piece as usize;
            }
        }
    }
    best.ok_or_else(|| GoalError::Invalid("empty damage experiment".into()))
}

pub(super) fn test(t: &Trial<'_>, page: usize, v: Victim) -> Result<Value> {
    measure::unchanged(t)?;
    let original = &t.items[v.index];
    let piece = original.bytes.div_ceil(2);
    let grouped = !t.inv.extent_counts.is_empty();
    let (file, offset, bytes) = if grouped {
        let groups = media::groups(t.inv)?;
        (groups[v.extent].name.clone(), v.offset, v.length)
    } else {
        (name(original), 0, piece)
    };
    let path = t.slot(v.slot).join(file);
    let mut damaged = fs::read(&path)?;
    ensure(
        damaged.len() as u64 == bytes && offset < damaged.len(),
        "bad damage span",
    )?;
    let before = damaged.clone();
    damaged[offset] ^= 1;
    fs::write(&path, damaged)?;
    let refused = measure::unchanged(t).is_err();
    ensure(refused, "physical verifier accepted a changed piece")?;
    let mut start = 0;
    for end in media::boundaries(t.inv, page)? {
        if v.index >= end {
            start = end;
            continue;
        }
        let after = if start == 0 {
            0
        } else {
            t.items[start - 1].end
        };
        let chunk = &t.items[start..end];
        let mut members = [Member::default(); 8];
        for item in chunk {
            for slot in roles(item) {
                members[slot].checked += 1;
                members[slot].read_bytes += item.bytes.div_ceil(2);
            }
        }
        let bad = &mut members[v.slot];
        bad.damaged = 1;
        bad.repaired = 1;
        bad.written_bytes = bytes;
        bad.readback_bytes = bytes;
        let rejected = match v.role {
            0 if grouped => 3,
            0 => 2,
            1 => 1,
            _ => 0,
        };
        let actual = t.case.cli(
            "repair-code",
            &[
                t.catalog,
                Path::new("--tier-code"),
                t.pool,
                Path::new("--ranges"),
                Path::new(&page.to_string()),
                Path::new("--after"),
                Path::new(&after.to_string()),
            ],
        )?;
        let through = t.items[end - 1].end;
        ensure(
            actual
                == json!({"store_id":t.id,"head":t.case.plan.total_commits(),"external_through":t.inv.transactions,
            "external_ranges":t.inv.ranges,"external_bytes":t.inv.object_bytes,"after":after,"through":through,
            "next":(through<t.inv.transactions).then_some(through),"group":null,"withhold":null,"scanned_ranges":chunk.len(),
            "shard_bytes":share(chunk),"source_read_bytes":0,"pair_checks":chunk.len()+rejected,"pair_rejections":rejected,
            "members":members})
                && fs::read(path)? == before,
            "damage charge or whole-file reconstruction mismatch",
        )?;
        measure::unchanged(t)?;
        return Ok(
            json!({"range":v.index+1,"slot":v.slot,"role":v.role,"offset":offset,
            "damaged_piece_bytes":piece,"written_bytes":bytes,"readback_bytes":bytes,
            "amplification":bytes as f64/piece as f64,"repair":actual}),
        );
    }
    Err(GoalError::Invalid("victim is not covered by repair".into()))
}
