use super::super::super::archive::{Overlay, Tip};
use super::super::super::{BAD, CACHE, LIMIT, ensure};
use super::super::{HEADER, Pair};
use super::{SELECT_DIR, check_private_root, read_selection, recover_authority};
use crate::backup::{BackupOptions, restore, verify};
use crate::{Result, STORE_FILE, Store};
use std::fs::{self, OpenOptions};
use std::os::unix::fs::FileExt;
use std::path::Path;

pub(super) struct Refusals {
    pub damaged_slot: u64,
    pub stale: u64,
    pub missing: u64,
    pub wrong_base: u64,
    pub ninth: u64,
    pub destination: u64,
    pub second_store: u64,
    pub unchanged: bool,
}

fn write_selection(path: &Path, bytes: &[u8]) -> Result<()> {
    fs::write(path, bytes)?;
    Ok(())
}

pub(super) fn run(root: &Path, base: &str) -> Result<Refusals> {
    check_private_root(root)?;
    let (selection_bytes, selected) = read_selection(root)?;
    ensure(selected.base == base && selected.n > 0, BAD)?;
    let sel_path = root.join(SELECT_DIR).join("latest");
    let cursor = Overlay::open(root)?.cursor.n;
    ensure(cursor == selected.n && cursor > 0, BAD)?;
    let package = root.join("protected");
    let pair = Pair::open(root, false)?;
    let body_file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(root.join("queue").join("slots"))?;
    let marker_file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(root.join("witness").join("slots"))?;
    let marker = pair.marker.read(selected.n)?;
    let body = pair.body.read(selected.n)?;
    let mut damaged = 0u64;
    let marker_at = pair.marker.offset(selected.n) + HEADER as u64;
    marker_file.write_all_at(b"X", marker_at)?;
    marker_file.sync_all()?;
    if recover_authority(root, base).is_err() {
        damaged += 1;
    }
    marker_file.write_all_at(&marker, marker_at)?;
    marker_file.sync_all()?;
    let body_at = pair.body.offset(selected.n) + HEADER as u64;
    body_file.write_all_at(b"X", body_at)?;
    body_file.sync_all()?;
    if recover_authority(root, base).is_err() {
        damaged += 1;
    }
    body_file.write_all_at(&body, body_at)?;
    body_file.sync_all()?;

    let stale_bytes = pair.marker.read(cursor - 1)?;
    let stale_tip: Tip = serde_json::from_slice(&stale_bytes).map_err(|_| BAD)?;
    ensure(
        serde_json::to_vec(&stale_tip).map_err(|_| BAD)? == stale_bytes,
        BAD,
    )?;
    let mut stale = 0u64;
    write_selection(&sel_path, &stale_bytes)?;
    if recover_authority(root, base).is_err() {
        stale += 1;
    }
    write_selection(&sel_path, &selection_bytes)?;

    fs::remove_file(&sel_path)?;
    let mut missing = 0u64;
    if read_selection(root).is_err() && recover_authority(root, base).is_err() {
        missing += 1;
    }
    write_selection(&sel_path, &selection_bytes)?;

    let wrong = Tip {
        base: "quay-foreign-base".into(),
        n: selected.n,
        hash: selected.hash.clone(),
    };
    let wrong_bytes = serde_json::to_vec(&wrong).map_err(|_| BAD)?;
    let mut wrong_base = 0u64;
    write_selection(&sel_path, &wrong_bytes)?;
    if recover_authority(root, base).is_err() {
        wrong_base += 1;
    }
    write_selection(&sel_path, &selection_bytes)?;

    let ninth = Tip {
        base: base.to_owned(),
        n: cursor.checked_add(LIMIT + 1).ok_or(BAD)?,
        hash: selected.hash.clone(),
    };
    let ninth_bytes = serde_json::to_vec(&ninth).map_err(|_| BAD)?;
    let mut ninth_refused = 0u64;
    write_selection(&sel_path, &ninth_bytes)?;
    if recover_authority(root, base).is_err() {
        ninth_refused += 1;
    }
    write_selection(&sel_path, &selection_bytes)?;

    let occupied = root.join("occupied");
    fs::create_dir(&occupied)?;
    fs::write(occupied.join("keep"), b"keep")?;
    let mut destination = 0u64;
    if restore(&package, &occupied, BackupOptions::default()).is_err()
        && fs::read(occupied.join("keep"))? == b"keep"
        && !occupied.join(STORE_FILE).exists()
    {
        destination += 1;
    }
    let inside = package.join("inside");
    if restore(&package, &inside, BackupOptions::default()).is_err() && !inside.exists() {
        destination += 1;
    }

    let mut second_store = 0u64;
    {
        let active = Store::open(root.join("recovered"), CACHE)?;
        let before = active.info()?;
        if Store::open(root.join("recovered"), CACHE).is_err() && active.info()? == before {
            second_store += 1;
        }
    }
    drop(pair);
    ensure(
        fs::read(&sel_path)? == selection_bytes
            && read_selection(root)?.1 == selected
            && verify(&package, BackupOptions::default())?.sha256 == base
            && recover_authority(root, base)?.0.cursor == selected,
        BAD,
    )?;
    ensure(
        damaged == 2
            && stale == 1
            && missing == 1
            && wrong_base == 1
            && ninth_refused == 1
            && destination == 2
            && second_store == 1,
        BAD,
    )?;
    Ok(Refusals {
        damaged_slot: damaged,
        stale,
        missing,
        wrong_base,
        ninth: ninth_refused,
        destination,
        second_store,
        unchanged: true,
    })
}
