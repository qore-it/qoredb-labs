use std::path::Path;

use super::super::{Checkpoint, Image, RecoveryWork, Replay, State, redo};
use super::lane::{Lane, WITNESS_READ_BYTES, Witness};
use super::pages;
use super::root::Root;
use crate::{Error, Result};

#[cfg(test)]
mod tests;

pub(super) struct Recovered {
    pub(super) state: State,
    pub(super) end: u64,
    pub(super) replay: Replay,
    pub(super) witnesses: Vec<Witness>,
}

pub(super) fn load(root: &Path, watermark: Root, lane: &Lane) -> Result<Recovered> {
    if lane.file().metadata()?.len() < watermark.newest_end {
        return Err(Error::Corrupt(
            "fused lane is shorter than the checkpoint watermark",
        ));
    }
    let floor = watermark.state.floor();
    let (base, image, header_reads) = select_image(root, watermark)?;
    let witnesses = lane.active(floor.through)?;
    let mut tip = floor.through;
    let mut end = watermark.floor_end;
    let mut anchor = floor.anchor;
    let mut info = watermark.state.info;
    let cold_head = info.head - watermark.state.tip;
    let mut checked_checkpoint = tip == watermark.state.tip;
    let mut replayed_bytes = 0;
    let mut verified_lane_bytes = WITNESS_READ_BYTES;

    // Check covered bodies too: the newest checkpoint still references their payload.
    for witness in &witnesses {
        if tip.checked_add(1) != Some(witness.first) || witness.offset != end {
            return Err(Error::Corrupt("fused witness chain has a gap or overlap"));
        }
        if witness.first <= base.through && witness.last() > base.through {
            return Err(Error::Corrupt("fused checkpoint splits a publication"));
        }
        let body = lane.read_body(witness)?;
        let apply = witness.first > base.through;
        anchor = apply_redo(witness, &body, anchor, &image, apply)?;
        tip = witness.last();
        end = witness.end();
        info = witness.info;
        if anchor != witness.anchor
            || cold_head.checked_add(tip) != Some(info.head)
            || info.store_id != watermark.state.info.store_id
            || info.recovery_mode != watermark.state.info.recovery_mode
            || info.events < info.head
        {
            return Err(Error::Corrupt("fused witness does not match its decisions"));
        }
        if tip == watermark.state.tip {
            if anchor != watermark.state.anchor
                || end != watermark.newest_end
                || info != watermark.state.info
            {
                return Err(Error::Corrupt(
                    "fused lane differs from checkpoint watermark",
                ));
            }
            checked_checkpoint = true;
        } else if tip > watermark.state.tip && !checked_checkpoint {
            return Err(Error::Corrupt("fused chain skips the checkpoint watermark"));
        }
        verified_lane_bytes += witness.body_len();
        if apply {
            replayed_bytes += witness.body_len();
        }
    }
    if !checked_checkpoint {
        return Err(Error::Corrupt(
            "fused witness missing below checkpoint watermark",
        ));
    }
    let state = State {
        info,
        tip,
        anchor,
        ..watermark.state
    };
    state.validate()?;
    let replay_base_read_bytes = image.base_read_bytes();
    Ok(Recovered {
        state,
        end,
        witnesses,
        replay: Replay {
            base,
            image,
            work: RecoveryWork {
                available: true,
                checkpoint_generation: base.generation,
                newest_generation: state.newest.generation,
                checkpoint_file_bytes: base.len,
                replayed_records: tip - base.through,
                replayed_bytes,
                verified_lane_bytes,
                replay_base_read_bytes,
                checkpoint_read_bytes_at_open: 0,
                checkpoint_read_bytes: header_reads,
            },
        },
    })
}

fn select_image(root: &Path, watermark: Root) -> Result<(Checkpoint, Image, u64)> {
    if !watermark.indexed {
        let (base, file, reads) = Replay::select_base(root, watermark.state)?;
        return Ok((base, Image::new(file, base.len)?, reads));
    }
    let mut reads = 0;
    let newest = watermark.state.newest;
    if let Some(reader) = pages::open(root, newest, &mut reads)? {
        return Ok((
            newest,
            Image::with_base(Box::new(reader), newest.len)?,
            reads,
        ));
    }
    let older = watermark
        .state
        .older
        .ok_or(Error::Corrupt("no usable indexed checkpoint"))?;
    let reader = pages::open(root, older, &mut reads)?
        .ok_or(Error::Corrupt("no usable indexed checkpoint"))?;
    Ok((older, Image::with_base(Box::new(reader), older.len)?, reads))
}

fn apply_redo(
    witness: &Witness,
    body: &[u8],
    mut anchor: [u8; 32],
    image: &Image,
    apply: bool,
) -> Result<[u8; 32]> {
    let mut position = witness.payload_bytes as usize;
    for (index, bytes) in (witness.first..=witness.last()).zip(witness.deltas) {
        let end = position + bytes as usize;
        let record = body
            .get(position..end)
            .ok_or(Error::Corrupt("fused body is shorter than its deltas"))?;
        anchor = redo::decode(record, index, anchor, |change| {
            if apply {
                image
                    .apply(&change)
                    .map_err(|_| Error::Corrupt("fused delta exceeds image bounds"))?;
            }
            Ok(())
        })?;
        position = end;
    }
    if position != body.len() {
        return Err(Error::Corrupt("fused body has trailing bytes"));
    }
    Ok(anchor)
}
