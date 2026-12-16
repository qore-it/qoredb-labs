//! Recreate the catalog-bound seal from the separately decoded four-group files.
use super::*;
use crate::bench_server::frame_inventory::extents;
use sha2::{Digest, Sha256};

pub(super) fn expected(subject: &Subject, plan: &oracle::Plan) -> Result<[u8; 32]> {
    let inv = &subject.inventory;
    let groups = extents::plan(&extents::originals(inv), &inv.code_slots, &subject.counts)?;
    let mut hash = Sha256::new();
    hash.update(b"QoreDB/domain-trial/v1");
    hash.update([plan.roles[0].len() as u8]);
    hash.update(subject.id.0);
    for extent in groups {
        let stem = extent
            .name
            .strip_suffix(".qex")
            .ok_or_else(|| invalid("bad grouped name"))?;
        let extent_id = oracle::hex_digest(&format!("{stem}.qpk"))?;
        let mut offsets = [0u64; 8];
        for i in extent.first..extent.first + extent.count {
            let slots = inv.code_slots[i];
            let mask = slots
                .iter()
                .fold(0u8, |m, s| m | (((s & 1) as u8) << (s / 2)));
            let (magic, code) = match inv.code_mode.as_deref() {
                Some("balanced") => (b"QXB1", mask & 7),
                Some("online") => (b"QXO1", mask),
                Some("window") => (b"QXW1", mask | ((inv.widths[i] - 1) << 4)),
                _ => return Err(invalid("unknown domain control placement")),
            };
            let key = inv.objects[i].1;
            let mut record = Vec::with_capacity(408);
            record.extend(magic);
            record.extend(plan.objects[i].length.to_be_bytes());
            record[4] = code;
            record.extend(plan.objects[i].digest);
            record.extend(Sha256::digest(&record));
            record.extend(b"QFE1");
            record.extend(6u32.to_be_bytes());
            let mut end = 0u32;
            for seq in i * 6..(i + 1) * 6 {
                end += inv.sizes[seq].0 as u32;
                record.extend(end.to_be_bytes());
                record.extend(inv.frames[seq].stored_hash);
            }
            record.extend(extent_id);
            record.extend((6 * extent.first as u64).to_be_bytes());
            record.extend([
                (i - extent.first) as u8,
                (extent.count - 1) as u8,
                extent.lengths.iter().filter(|v| **v > 0).count() as u8,
                0,
            ]);
            for values in [&offsets, &extent.lengths] {
                for s in slots {
                    record.extend((values[s] as u32).to_be_bytes());
                }
            }
            for s in slots {
                offsets[s] += plan.objects[i].length.div_ceil(2);
            }
            let mut proof = Sha256::new();
            proof.update(b"qoredb/tier-proof/v1");
            proof.update(subject.id.0);
            proof.update(key.to_be_bytes());
            proof.update(&record);
            record.extend(proof.finalize());
            ensure(record.len() == 408, "unexpected reference width")?;
            hash.update(key.to_be_bytes());
            hash.update(408u64.to_be_bytes());
            hash.update(record);
            for &s in &plan.roles[i] {
                hash.update([s as u8]);
            }
        }
        ensure(offsets == extent.lengths, "incomplete reference offsets")?;
    }
    Ok(hash.finalize().into())
}
