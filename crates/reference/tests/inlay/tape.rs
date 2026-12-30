//! The last sector can be partial; the selected cut fixes its exact length.
use crate::disk::{self, Meter};
use crate::model::Manifest;
use crate::wire::{ANSWER, Answer, PAGE, Result};
use std::fs::{File, OpenOptions};
use std::os::unix::fs::FileExt;
use std::path::Path;

fn read(file: &File, start: usize, len: usize, m: &mut Meter) -> Result<Vec<u8>> {
    let mut bytes = vec![0; len];
    file.read_exact_at(&mut bytes, start as u64)
        .map_err(|_| "tape cut")?;
    m.tape_reads += 1;
    m.tape_read_bytes += len as u64;
    Ok(bytes)
}

fn sector(file: &File, sel: &Manifest, block: usize, m: &mut Meter) -> Result<Vec<u8>> {
    let start = block * PAGE;
    let end = (sel.through as usize * ANSWER).min(start + PAGE);
    need!(start < end, "tape bounds");
    let data = read(file, start, end - start, m)?;
    need!(
        sel.tape_seals.get(block) == Some(&disk::sha(&data)),
        "tape seal"
    );
    Ok(data)
}

pub fn answer(dir: &Path, sel: &Manifest, ordinal: u64, m: &mut Meter) -> Result<Answer> {
    need!(ordinal != 0 && ordinal <= sel.through, "ordinal range");
    let file = File::open(disk::tape_path(dir)).map_err(|_| "missing-tape")?;
    let start = (ordinal as usize - 1) * ANSWER;
    let offset = start % PAGE;
    let mut data = sector(&file, sel, start / PAGE, m)?;
    if offset + ANSWER > PAGE {
        data.extend(sector(&file, sel, start / PAGE + 1, m)?);
    }
    Answer::decode(
        data.get(offset..offset + ANSWER)
            .ok_or("tape cut")?
            .try_into()
            .unwrap(),
    )
}

pub fn verify_prefix(dir: &Path, old: &Manifest, m: &mut Meter) -> Result<()> {
    let len = old.through as usize * ANSWER;
    if !len.is_multiple_of(PAGE) {
        let file = File::open(disk::tape_path(dir)).map_err(|_| "missing-tape")?;
        sector(&file, old, len / PAGE, m)?;
    }
    Ok(())
}

pub fn append(
    dir: &Path,
    before: &Manifest,
    after: &mut Manifest,
    tail: &[u8],
    m: &mut Meter,
) -> Result<()> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(disk::tape_path(dir))
        .map_err(|_| "missing-tape")?;
    let at = before.through as usize * ANSWER;
    need!(
        file.metadata().map_err(|_| "tape metadata")?.len() == at as u64,
        "tape cut"
    );
    need!(
        tail.len() == before.front.len() * ANSWER && after.tape_seals == before.tape_seals,
        "tape delta"
    );
    let first = at / PAGE;
    let mut expected = if at.is_multiple_of(PAGE) {
        vec![]
    } else {
        sector(&file, before, first, m)?
    };
    expected.extend_from_slice(tail);
    file.write_all_at(tail, at as u64)
        .and_then(|_| file.sync_all())
        .map_err(|_| "tape write")?;
    m.tape_writes += 1;
    m.tape_write_bytes += tail.len() as u64;
    let checked = read(&file, first * PAGE, expected.len(), m)?;
    m.tape_verification_bytes += checked.len() as u64;
    need!(expected == checked, "tape readback");
    after.tape_seals.truncate(first);
    after.tape_seals.extend(checked.chunks(PAGE).map(disk::sha));
    Ok(())
}
