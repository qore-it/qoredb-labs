//! Voter records, quorum evidence, installation and repair.

use super::frame::{Frame, Result, StateView, Stored, image_name, solo_name};
use crate::model::{Entry, Intent, Root};
use crate::store::{self, Cat, Layout, Ledger, REQUIRED, VOTERS};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry as MapEntry};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Serialize)]
pub struct Rejects {
    pub insufficient: u64,
    pub wrong_parent: u64,
    pub stale_policy: u64,
    pub unauthorized: u64,
    pub corrupt: u64,
    pub split: u64,
}

pub struct AcceptedFrame {
    pub frame: Frame,
    pub votes: usize,
    pub root: Root,
}

pub struct InstallCheck {
    pub installed: usize,
    pub repaired: usize,
    pub reinstall_bytes: u64,
    pub through: u64,
    pub chain: Vec<String>,
}

fn files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    if !dir.exists() {
        return Ok(out);
    }
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_file() {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

fn stored(frame: &Frame, image: Option<&Root>) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(&Stored {
        frame: frame.clone(),
        image: image.cloned(),
    })?)
}

pub fn write_one(
    voter: &Path,
    layout: Layout,
    frame: &Frame,
    image: Option<&Root>,
    ledger: &mut Ledger,
    cat: Cat,
) -> Result<()> {
    store::ensure_dir(voter)?;
    if layout == Layout::Solo {
        store::ensure_dir(&voter.join("decisions"))?;
    }
    if layout == Layout::Image {
        store::ensure_dir(&voter.join("images"))?;
    }
    let io = match layout {
        Layout::Solo => {
            if frame.positions.len() != 1 {
                return Err("Solo stores exactly one accepted position per frame".into());
            }
            let bytes = stored(frame, None)?;
            store::put(&voter.join(solo_name(frame)), &bytes)?
        }
        Layout::Log => {
            let mut line = stored(frame, None)?;
            line.push(b'\n');
            store::append(&voter.join("chain.jsonl"), &line)?
        }
        Layout::Image => {
            let image = image.ok_or("image layout needs a state image")?;
            let bytes = stored(frame, Some(image))?;
            store::put(&voter.join(image_name(frame)), &bytes)?
        }
    };
    ledger.add(cat, io);
    Ok(())
}

pub fn write_frame(
    dir: &Path,
    layout: Layout,
    frame: &Frame,
    image: Option<&Root>,
    count: usize,
    ledger: &mut Ledger,
) -> Result<()> {
    frame
        .check_shape()
        .map_err(|reason| format!("refusing to write a {reason} frame"))?;
    for voter in 0..count {
        write_one(
            &store::voter(dir, voter),
            layout,
            frame,
            image,
            ledger,
            Cat::Frame,
        )?;
        ledger.votes += 1;
    }
    Ok(())
}

fn parse(bytes: &[u8], layout: Layout) -> std::result::Result<Frame, &'static str> {
    let stored: Stored = serde_json::from_slice(bytes).map_err(|_| "corrupt")?;
    stored.frame.check_shape()?;
    if stored.frame.layout != layout.name() {
        return Err("shape");
    }
    if layout == Layout::Image {
        let image = stored.image.as_ref().ok_or("corrupt")?;
        if image.through != stored.frame.coverage
            || image.state_sha256() != stored.frame.state
            || image.feed_sha256() != stored.frame.feed
            || image.ops.len() != image.through as usize
            || image.feed.len() != image.ops.len()
            || !image.ops.ends_with(&stored.frame.members)
            || !image.feed.ends_with(&stored.frame.entries)
        {
            return Err("corrupt");
        }
    }
    Ok(stored.frame)
}

pub fn voter_frames(
    voter: &Path,
    layout: Layout,
    ledger: &mut Ledger,
) -> Result<Vec<std::result::Result<Frame, &'static str>>> {
    let mut out = Vec::new();
    match layout {
        Layout::Solo => {
            for path in files(&voter.join("decisions"))? {
                let bytes = store::read_counted(&path, ledger)?;
                out.push(parse(&bytes, layout));
            }
        }
        Layout::Log => {
            if let Some(bytes) = store::read_if(&voter.join("chain.jsonl"))? {
                ledger.read(store::Io {
                    bytes: bytes.len() as u64,
                    syncs: 0,
                });
                for line in bytes
                    .split(|byte| *byte == b'\n')
                    .filter(|line| !line.is_empty())
                {
                    out.push(parse(line, layout));
                }
            }
        }
        Layout::Image => {
            for path in files(&voter.join("images"))? {
                let bytes = store::read_counted(&path, ledger)?;
                out.push(parse(&bytes, layout));
            }
        }
    }
    Ok(out)
}

pub fn history(
    dir: &Path,
    layout: Layout,
    skip: Option<usize>,
    base_sha256: &str,
    ledger: &mut Ledger,
) -> Result<(Vec<(Frame, usize)>, Rejects)> {
    let mut gens: BTreeMap<u64, BTreeMap<String, (usize, Frame)>> = BTreeMap::new();
    let mut rejects = Rejects::default();
    for voter in 0..VOTERS {
        if Some(voter) == skip {
            continue;
        }
        let mut seen = BTreeSet::new();
        for item in voter_frames(&store::voter(dir, voter), layout, ledger)? {
            if let Ok(f) = &item
                && !seen.insert(f.generation)
            {
                return Err(
                    "duplicate voter generation could create incompatible majorities".into(),
                );
            }
            match item {
                Ok(frame) => match gens
                    .entry(frame.generation)
                    .or_default()
                    .entry(frame.digest.clone())
                {
                    MapEntry::Occupied(mut slot) => slot.get_mut().0 += 1,
                    MapEntry::Vacant(slot) => {
                        slot.insert((1, frame));
                    }
                },
                Err("stale-policy") => rejects.stale_policy += 1,
                Err("unauthorized") => rejects.unauthorized += 1,
                Err(_) => rejects.corrupt += 1,
            }
        }
    }
    let mut accepted = Vec::new();
    let mut prev = base_sha256.to_string();
    let mut through = 0;
    for group in gens.into_values() {
        let mut majority: Vec<(usize, Frame)> = group
            .into_values()
            .filter(|(votes, _)| *votes >= REQUIRED)
            .collect();
        if majority.is_empty() {
            rejects.insufficient += 1;
            continue;
        }
        if majority.len() > 1 {
            return Err("two incompatible majorities at one generation".into());
        }
        let (votes, frame) = majority.remove(0);
        match frame.verify(layout, &prev) {
            Ok(()) => {
                if frame.positions.first() != Some(&(through + 1)) {
                    return Err("noncontiguous accepted history".into());
                }
                through = frame.coverage;
                prev = frame.digest.clone();
                accepted.push((frame, votes));
            }
            Err(reason) => {
                return Err(format!("majority frame {} is {reason}", frame.generation).into());
            }
        }
    }
    Ok((accepted, rejects))
}

pub fn max_gen(dir: &Path, layout: Layout, ledger: &mut Ledger) -> Result<u64> {
    let mut max = 0;
    for voter in 0..VOTERS {
        for frame in voter_frames(&store::voter(dir, voter), layout, ledger)?
            .into_iter()
            .flatten()
        {
            max = max.max(frame.generation);
        }
    }
    Ok(max)
}

pub fn install(
    dir: &Path,
    layout: Layout,
    frame: &Frame,
    image: Option<&Root>,
    ledger: &mut Ledger,
) -> Result<u64> {
    let target = dir.join("installed");
    store::ensure_dir(&target)?;
    let mut bytes = 0;
    match layout {
        Layout::Solo => {
            if frame.positions.len() != 1 {
                return Err("Solo installs one position per record".into());
            }
            store::ensure_dir(&target.join("decisions"))?;
            let record = stored(frame, None)?;
            let io = store::put(&target.join(solo_name(frame)), &record)?;
            ledger.add(Cat::Install, io);
            bytes += io.bytes;
        }
        Layout::Log => {
            let mut line = stored(frame, None)?;
            line.push(b'\n');
            let io = store::append(&target.join("log.jsonl"), &line)?;
            ledger.add(Cat::Install, io);
            bytes += io.bytes;
        }
        Layout::Image => {
            let image = image.ok_or("image layout needs a state image")?;
            let record = stored(frame, Some(image))?;
            let io = store::atomic(&target, "image.json", &record)?;
            ledger.add(Cat::Install, io);
            bytes += io.bytes;
        }
    }
    let head = format!(
        "{{\"through\":{},\"generation\":{},\"digest\":\"{}\",\"layout\":\"{}\"}}",
        frame.coverage, frame.generation, frame.digest, frame.layout
    );
    let io = store::atomic(&target, "head.json", head.as_bytes())?;
    ledger.add(Cat::Manifest, io);
    if let Some(root) = image {
        write_state(dir, root, ledger)?;
    }
    Ok(bytes)
}

pub fn write_state(dir: &Path, root: &Root, ledger: &mut Ledger) -> Result<()> {
    let target = dir.join("installed");
    store::ensure_dir(&target)?;
    let bytes = serde_json::to_vec(&StateView::of(root))?;
    let io = store::atomic(&target, "state.json", &bytes)?;
    ledger.add(Cat::Manifest, io);
    Ok(())
}

pub fn read_state(dir: &Path, ledger: &mut Ledger) -> Result<StateView> {
    let bytes = store::read_counted(&dir.join("installed/state.json"), ledger)?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn installed_frames(dir: &Path, layout: Layout, ledger: &mut Ledger) -> Result<Vec<Frame>> {
    let target = dir.join("installed");
    let mut out = Vec::new();
    match layout {
        Layout::Solo => {
            for path in files(&target.join("decisions"))? {
                let bytes = store::read_counted(&path, ledger)?;
                out.push(
                    parse(&bytes, layout)
                        .map_err(|reason| format!("installed record is {reason}"))?,
                );
            }
        }
        Layout::Log => {
            if let Some(bytes) = store::read_if(&target.join("log.jsonl"))? {
                ledger.read(store::Io {
                    bytes: bytes.len() as u64,
                    syncs: 0,
                });
                for line in bytes
                    .split(|byte| *byte == b'\n')
                    .filter(|line| !line.is_empty())
                {
                    out.push(
                        parse(line, layout)
                            .map_err(|reason| format!("installed record is {reason}"))?,
                    );
                }
            }
        }
        Layout::Image => {
            if let Some(bytes) = store::read_if(&target.join("image.json"))? {
                ledger.read(store::Io {
                    bytes: bytes.len() as u64,
                    syncs: 0,
                });
                out.push(
                    parse(&bytes, layout)
                        .map_err(|reason| format!("installed record is {reason}"))?,
                );
            }
        }
    }
    Ok(out)
}

pub fn installed_entries(
    dir: &Path,
    layout: Layout,
    ledger: &mut Ledger,
) -> Result<Vec<(Intent, Entry)>> {
    if layout == Layout::Image {
        let bytes = store::read_counted(&dir.join("installed/image.json"), ledger)?;
        let stored: Stored = serde_json::from_slice(&bytes)?;
        stored
            .frame
            .check_shape()
            .map_err(|reason| format!("installed image is {reason}"))?;
        let image = stored.image.ok_or("image layout needs a state image")?;
        if image.ops.len() != image.feed.len() {
            return Err("installed image provenance is incomplete".into());
        }
        return Ok(image.ops.into_iter().zip(image.feed).collect());
    }
    let frames = installed_frames(dir, layout, ledger)?;
    let mut out = Vec::new();
    for frame in &frames {
        out.extend(
            frame
                .members
                .iter()
                .cloned()
                .zip(frame.entries.iter().cloned()),
        );
    }
    Ok(out)
}

pub fn reconcile_install(
    dir: &Path,
    layout: Layout,
    accepted: &[AcceptedFrame],
    base_sha256: &str,
    ledger: &mut Ledger,
) -> Result<InstallCheck> {
    let installed = installed_frames(dir, layout, ledger)?;
    let installed_prefix = if layout == Layout::Image {
        match installed.last() {
            None => 0,
            Some(frame) => {
                accepted
                    .iter()
                    .position(|item| item.frame.digest == frame.digest)
                    .ok_or("installation beyond accepted authority")?
                    + 1
            }
        }
    } else {
        if installed.len() > accepted.len() {
            return Err("installation beyond accepted authority".into());
        }
        let mut prev = base_sha256.to_string();
        for (index, frame) in installed.iter().enumerate() {
            if frame.prev != prev {
                return Err("installed chain is broken".into());
            }
            if frame.digest != accepted[index].frame.digest {
                return Err("installed history disagrees with accepted votes".into());
            }
            prev = frame.digest.clone();
        }
        installed.len()
    };
    let mut repaired = 0;
    let mut reinstall_bytes = 0;
    for item in &accepted[installed_prefix..] {
        reinstall_bytes += install(dir, layout, &item.frame, Some(&item.root), ledger)?;
        repaired += 1;
    }
    Ok(InstallCheck {
        installed: installed_prefix,
        repaired,
        reinstall_bytes,
        through: accepted.last().map(|item| item.frame.coverage).unwrap_or(0),
        chain: accepted
            .iter()
            .map(|item| item.frame.digest.clone())
            .collect(),
    })
}

pub fn repair_voters(
    dir: &Path,
    layout: Layout,
    accepted: &[AcceptedFrame],
    ledger: &mut Ledger,
) -> Result<u64> {
    let mut repaired = 0;
    for voter in 0..VOTERS {
        let vdir = store::voter(dir, voter);
        let existing = voter_frames(&vdir, layout, ledger)?
            .into_iter()
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if existing.len() > accepted.len()
            || existing.iter().zip(accepted).any(|(a, b)| *a != b.frame)
        {
            return Err("refusing to overwrite unresolved voter evidence".into());
        }
        for item in &accepted[existing.len()..] {
            write_one(
                &vdir,
                layout,
                &item.frame,
                Some(&item.root),
                ledger,
                Cat::Repair,
            )?;
            ledger.repair_votes += 1;
            repaired += 1;
        }
    }
    Ok(repaired)
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;
