//! Replies, bounded waits, refused requests and physical shard surgery.
use super::{Result, Status, ensure, invalid};
use crate::check_store::placement::{Object, Policy, RANGES, model};
use crate::check_store::runner::service::transport::Peer;
use crate::check_store::tier_code;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// One bounded local wait for a scrub state.
const WAIT: Duration = Duration::from_secs(60);
/// The short settle window of a state that must not move on its own.
const SETTLE: Duration = Duration::from_millis(30);

/// One parsed `code_scrub` reply, bound to this store.
pub(super) fn status(peer: &mut Peer, store: [u8; 16]) -> Result<Status> {
    let value = peer.code_scrub()?;
    let status =
        Status::parse(value.clone()).map_err(|error| invalid(&format!("{error}: {value}")))?;
    status.bound(store)?;
    Ok(status)
}

/// Poll until the predicate holds, refusing any move backwards.
pub(super) fn settled(
    peer: &mut Peer,
    store: [u8; 16],
    label: &str,
    ready: impl Fn(&Status) -> bool,
) -> Result<Status> {
    let end = Instant::now() + WAIT;
    let mut scanned = 0;
    let mut passes = 0;
    loop {
        let status = status(peer, store)?;
        ensure(
            status.work.scanned_ranges >= scanned && status.passes >= passes,
            "the coded scrub rewound its own work",
        )?;
        scanned = status.work.scanned_ranges;
        passes = status.passes;
        if ready(&status) {
            return Ok(status);
        }
        ensure(
            Instant::now() < end,
            &format!("the coded scrub never reached {label}: {status:?}"),
        )?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The same state after a short settle window: a bind that is going to move
/// on its own must have moved by now.
pub(super) fn steady(peer: &mut Peer, store: [u8; 16], state: &Status) -> Result<Status> {
    std::thread::sleep(SETTLE);
    let after = status(peer, store)?;
    ensure(
        after.work == state.work
            && after.return_work == state.return_work
            && after.phase == state.phase,
        "a parked scrub kept working",
    )?;
    Ok(after)
}

/// True when the request was refused: an error reply or a `false` answer,
/// never `true`. A lost connection is not a refusal.
pub(super) fn refused(peer: &mut Peer, request: Value) -> Result<bool> {
    match peer.rpc(request.clone()) {
        Ok(Value::Bool(false)) => Ok(true),
        Ok(other) => Err(invalid(&format!("a refused {request} answered {other}"))),
        Err(error) if error.to_string().contains("service error") => Ok(true),
        Err(error) => Err(error),
    }
}

/// The foreground coded status, optionally bound to one available mask.
pub(super) fn live(
    peer: &mut Peer,
    store: [u8; 16],
    mask: Option<u8>,
) -> Result<tier_code::Status> {
    let live = tier_code::Status::parse(peer.tier_code()?)?;
    live.bound(store)?;
    ensure(
        live.enabled && live.shards == tier_code::ROLES,
        "the foreground coding is not the four-group pool",
    )?;
    if let Some(mask) = mask {
        ensure(
            live.available_mask == mask,
            &format!(
                "the foreground mask moved from {mask:02x} to {:02x}",
                live.available_mask
            ),
        )?;
    }
    Ok(live)
}

/// The mask of a binding that withholds one whole group.
pub(super) fn withheld_mask(group: u8) -> u8 {
    !(3 << (2 * group))
}

/// One routed file of one object.
pub(super) fn shard(dir: &str, object: &Object, role: u8) -> PathBuf {
    super::slot_path(dir, tier_code::role_slot(&object.digest, role))
        .join(format!("{}.q42", super::hex(&object.digest)))
}

/// Every expected file at its derived slot, compared with the control's bytes.
pub(super) struct Verified {
    pub names: u64,
    pub files: u64,
    pub bytes: u64,
}

pub(super) fn inventory(control: &super::Control, dir: &str) -> Result<Verified> {
    let verified = super::verify(Policy::Digest, &control.objects, dir, &control.dir)?;
    let halves = model::halves(&control.objects)?;
    ensure(
        verified.names == RANGES && verified.files == 4 * RANGES && verified.bytes == 4 * halves,
        "the returned binding does not hold four role pieces of every range",
    )?;
    Ok(Verified {
        names: verified.names,
        files: verified.files,
        bytes: verified.bytes,
    })
}

/// Every file of one group's two slots, without a directory listing of the
/// binding root.
pub(super) fn empty_group(dir: &str, group: u8) -> Result<u64> {
    let mut removed = 0;
    for slot in [2 * group, 2 * group + 1] {
        for entry in std::fs::read_dir(super::slot_path(dir, slot))? {
            let entry = entry?;
            ensure(
                entry.file_type()?.is_file(),
                "a coded slot holds a directory",
            )?;
            std::fs::remove_file(entry.path())?;
            removed += 1;
        }
    }
    ensure(removed > 0, "the emptied group held no piece")?;
    Ok(removed)
}

/// Move both slot directories of one group away, so the bind sees them absent.
pub(super) fn hide_group(run: &super::Run<'_>, dir: &str, group: u8) -> Result<Vec<PathBuf>> {
    let stash = Path::new(&run.session.work).join("scrub-held-stash");
    std::fs::create_dir(&stash)?;
    let mut hidden = Vec::with_capacity(2);
    for slot in [2 * group, 2 * group + 1] {
        let target = stash.join(format!("slot-{slot}"));
        std::fs::rename(super::slot_path(dir, slot), &target)?;
        hidden.push(target);
    }
    ensure(
        !super::slot_path(dir, 2 * group).exists(),
        "a hidden slot directory is still present",
    )?;
    Ok(hidden)
}

/// Put the original directories back, byte-identical and in place.
pub(super) fn restore_group(dir: &str, hidden: &[PathBuf]) -> Result<()> {
    for path in hidden {
        let name = path
            .file_name()
            .ok_or_else(|| invalid("a hidden slot has no name"))?;
        std::fs::rename(path, Path::new(dir).join(name))?;
    }
    Ok(())
}

/// Replace one shard's bytes without changing its length.
pub(super) fn corrupt(path: &Path) -> Result<Vec<u8>> {
    let original = std::fs::read(path)?;
    ensure(!original.is_empty(), "a tampered shard would be empty")?;
    let mut bytes = original.clone();
    for byte in bytes.iter_mut().take(8) {
        *byte ^= 0xff;
    }
    ensure(bytes != original, "the tampered shard kept its bytes")?;
    std::fs::write(path, &bytes)?;
    Ok(original)
}

/// The documented refusal request of one held group.
pub(super) fn request(group: u64) -> Value {
    json!({"op": "code_scrub_return", "group": group})
}
