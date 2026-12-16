use super::super::{
    extent::{grouping::inspect, slot_path, tools},
    transport::{ExtentLaunch, Peer},
};
use super::{Control, Fixture, INTERVAL_MS, RANGES, Result, ensure, invalid};
use crate::bench_server::{frame_inventory, protocol::Tier};
use crate::check_store::{
    extent::Sheet,
    reflink::{Reading, file_bytes, pieces},
    scrub::Status,
};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

pub(super) use tools::{grouped as start, layout, settled as plain, workers};

pub(super) fn launch(policy: &Tier, width: Option<usize>, reflink: bool) -> ExtentLaunch<'_> {
    let launch = tools::launch(policy, width, Some(INTERVAL_MS), 1, 1);
    if reflink { launch.reflinked() } else { launch }
}

pub(super) fn mapped(
    f: &Fixture,
    control: &Control,
    sheet: &Sheet,
    dir: &str,
    extent: usize,
    slot: u8,
) -> Result<PathBuf> {
    let inventory = inspect(f, control, sheet, dir)?;
    let files = frame_inventory::extents::groups(&inventory)?;
    let file = files.get(extent).ok_or_else(|| invalid("unknown extent"))?;
    let path = slot_path(dir, slot).join(&file.name);
    ensure(
        fs::metadata(&path)?.len()
            == file_bytes(&pieces(&control.objects, &sheet.counts, extent, slot)?),
        "unexpected grouped file length",
    )?;
    Ok(path)
}

pub(super) fn corrupt(
    bytes: &mut [u8],
    control: &Control,
    sheet: &Sheet,
    extent: usize,
    slot: u8,
    damaged: &[u64],
) -> Result<()> {
    let parts = pieces(&control.objects, &sheet.counts, extent, slot)?;
    for index in damaged {
        let piece = parts
            .get(*index as usize)
            .ok_or_else(|| invalid("unknown damaged piece"))?;
        let offset = (piece.offset + piece.length / 2) as usize;
        *bytes
            .get_mut(offset)
            .ok_or_else(|| invalid("damage outside file"))? ^= 0xff;
    }
    Ok(())
}

pub(super) fn status(peer: &mut Peer, store: [u8; 16]) -> Result<Reading> {
    let sample = Reading::parse(peer.code_scrub()?, store)?;
    ensure(
        sample.status.head == RANGES && sample.status.interval_ms == Some(INTERVAL_MS),
        "unexpected repair head or scrub interval",
    )?;
    Ok(sample)
}

pub(super) fn settled(
    peer: &mut Peer,
    store: [u8; 16],
    label: &str,
    ready: impl Fn(&Status) -> bool,
) -> Result<Reading> {
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut last = (0, 0, 0);
    loop {
        let sample = status(peer, store)?;
        let s = &sample.status;
        ensure(
            s.work.scanned_ranges >= last.0
                && s.return_work.scanned_ranges >= last.1
                && s.passes >= last.2,
            "repair work moved backwards",
        )?;
        if ready(s) {
            return Ok(sample);
        }
        last = (
            s.work.scanned_ranges,
            s.return_work.scanned_ranges,
            s.passes,
        );
        ensure(
            Instant::now() < deadline,
            &format!("timed out waiting for {label}"),
        )?;
        std::thread::sleep(Duration::from_millis(5));
    }
}
