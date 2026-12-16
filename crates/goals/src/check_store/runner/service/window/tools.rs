//! Replies, offline status, physical inspection and role-byte verification.
use super::*;
use crate::bench_server::frame_inventory::{self, Inventory};
use crate::bench_server::protocol::StoreId;
use crate::check_store::placement::{Object, RANGES, Reported};
use crate::check_store::tier_code;
use crate::check_store::window::{Layout, Mode, Window};
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// The masked `code_placement` reply, parsed and bound to this store.
pub(super) fn layout(peer: &mut Peer, store: [u8; 16]) -> Result<Layout> {
    let value = peer.code_placement()?;
    let layout =
        Layout::parse(value.clone()).map_err(|error| invalid(&format!("{error}: {value}")))?;
    layout.bound(store)?;
    Ok(layout)
}

/// The `code_window` reply, parsed and bound to this store and head.
pub(super) fn reply(peer: &mut Peer, store: [u8; 16], head: u64) -> Result<Window> {
    let value = peer.code_window()?;
    let reply =
        Window::parse(value.clone()).map_err(|error| invalid(&format!("{error}: {value}")))?;
    reply.bound(store, head)?;
    Ok(reply)
}

/// The offline `status ROOT --code-layout --tier-code DIR` masked projection.
pub(super) fn offline(run: &mut Run<'_>, root: &str, dir: &str) -> Result<Layout> {
    let value = run
        .cmd(vec![
            "status".into(),
            root.into(),
            "--code-layout".into(),
            "--tier-code".into(),
            dir.into(),
        ])?
        .0;
    Layout::parse(value)
}

/// The offline thirteen-field projection of a legacy binding.
pub(super) fn offline_legacy(run: &mut Run<'_>, root: &str, dir: &str) -> Result<Reported> {
    let value = run
        .cmd(vec![
            "status".into(),
            root.into(),
            "--code-layout".into(),
            "--tier-code".into(),
            dir.into(),
        ])?
        .0;
    Reported::parse(value)
}

/// The exact slots and bytes the mode must hold, read from the files.
pub(super) fn inspect(mode: Mode, dir: &str, store: [u8; 16], widths: &[u8]) -> Result<Inventory> {
    frame_inventory::inspect_window(
        Path::new(dir),
        StoreId(store),
        RANGES as usize,
        mode.label(),
        widths,
    )
    .map_err(|error| {
        invalid(&format!(
            "the {} window inventory failed: {error}",
            mode.label()
        ))
    })
}

/// Poll the masked layout until the routed prefix reaches `target` without
/// accepting a rewind.
pub(super) fn wait_layout(peer: &mut Peer, store: [u8; 16], target: u64) -> Result<Layout> {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(40);
    let mut last = 0;
    loop {
        let layout = layout(peer, store)?;
        ensure(
            layout.external_through >= last,
            "the routed prefix rewound between reads",
        )?;
        last = layout.external_through;
        if layout.external_through == target {
            return Ok(layout);
        }
        ensure(
            layout.external_through < target && std::time::Instant::now() < end,
            "the masked placement did not route its sealed prefix",
        )?;
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The role slots of every object under one mask row, in role order.
pub(super) fn role_slots(masks: &[u8], objects: &[Object]) -> Vec<[usize; 4]> {
    objects
        .iter()
        .zip(masks)
        .map(|(object, mask)| {
            crate::check_store::window::slots(*mask, &object.digest).map(usize::from)
        })
        .collect()
}

/// Every expected file at its derived slot, compared with the control's role.
pub(super) struct Verified {
    pub names: u64,
    pub files: u64,
    pub bytes: u64,
}

fn slot_path(dir: &str, slot: u8) -> PathBuf {
    Path::new(dir).join(format!("slot-{slot}"))
}

fn read_piece(path: &Path, n: u64) -> Result<Vec<u8>> {
    use std::io::Read;
    let meta = path.symlink_metadata()?;
    ensure(
        meta.is_file() && meta.nlink() == 1 && meta.len() == n && n <= 1024,
        "expected a single small fixture shard",
    )?;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(n + 1)
        .read_to_end(&mut bytes)?;
    ensure(bytes.len() as u64 == n, "fixture shard changed size")?;
    Ok(bytes)
}

fn hex(digest: &[u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(super) fn verify(
    mode: Mode,
    masks: &[u8],
    objects: &[Object],
    dir: &str,
    control: &str,
) -> Result<Verified> {
    ensure(
        masks.len() == objects.len(),
        "the schedule does not name one mask per routed object",
    )?;
    let mut expected: BTreeMap<(u8, String), u64> = BTreeMap::new();
    let mut names = 0u64;
    let mut bytes = 0u64;
    for (index, object) in objects.iter().enumerate() {
        let file = format!("{}.q42", hex(&object.digest));
        for role in 0..tier_code::ROLES {
            let group = usize::from(tier_code::group(&object.digest, role));
            let slot = 2 * group as u8 + ((masks[index] >> group) & 1);
            let read =
                read_piece(&slot_path(dir, slot).join(&file), object.piece()).map_err(|error| {
                    invalid(&format!(
                        "the {} window lost {file} in slot {slot}: {error}",
                        mode.label()
                    ))
                })?;
            let reference = read_piece(
                &slot_path(control, tier_code::role_slot(&object.digest, role)).join(&file),
                object.piece(),
            )?;
            ensure(
                read == reference,
                "a masked shard differs from the same role of the control",
            )?;
            bytes += read.len() as u64;
            ensure(
                expected
                    .insert((slot, file.clone()), object.piece())
                    .is_none(),
                "two role files of one object claim the same slot",
            )?;
            names += u64::from(role == 0);
        }
    }
    let mut found = BTreeSet::new();
    for slot in 0..tier_code::MEMBERS {
        for entry in std::fs::read_dir(slot_path(dir, slot))? {
            let entry = entry?;
            let meta = entry.path().symlink_metadata()?;
            ensure(
                meta.is_file() && meta.nlink() == 1 && meta.len() > 0,
                "a coded slot holds a non-file entry",
            )?;
            let file = entry
                .file_name()
                .into_string()
                .map_err(|_| invalid("coded shard name is not UTF-8"))?;
            ensure(
                found.insert((slot, file)),
                "a coded slot holds a duplicate shard",
            )?;
        }
    }
    ensure(
        found.len() == expected.len() && found.iter().all(|key| expected.contains_key(key)),
        "a shard sits in a slot the window never assigns",
    )?;
    Ok(Verified {
        names,
        files: found.len() as u64,
        bytes,
    })
}
