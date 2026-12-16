//! Replies, bounded waits, refused requests and physical extent surgery.
use super::{RANGES, Result, ensure, invalid};
use crate::bench_server::protocol::Tier;
use crate::check_store::extent::{Layout, Workers};
use crate::check_store::runner::service::transport::{ExtentLaunch, Peer};
use crate::check_store::{scrub::Status, tier_code};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// One bounded local wait for a scrub state.
const WAIT: Duration = Duration::from_secs(60);
/// The short settle window of a state that must not move on its own.
const SETTLE: Duration = Duration::from_millis(30);

/// One parsed `code_scrub` reply, bound to this store and phase.
pub(super) fn status(peer: &mut Peer, store: [u8; 16]) -> Result<Status> {
    let value = peer.code_scrub()?;
    let status =
        Status::shape(value.clone()).map_err(|error| invalid(&format!("{error}: {value}")))?;
    status.bound(store)?;
    status.check_cursors()?;
    status.check_phase()?;
    Ok(status)
}

/// The flat grouped layout, bound to this store and the whole fixture prefix.
pub(in crate::check_store::runner::service) fn layout(
    peer: &mut Peer,
    store: [u8; 16],
) -> Result<Layout> {
    layout_of(peer, store, RANGES)
}

/// The flat grouped layout, bound to this store and one routed prefix.
pub(super) fn layout_of(peer: &mut Peer, store: [u8; 16], ranges: u64) -> Result<Layout> {
    let value = peer.code_extents()?;
    let layout =
        Layout::parse(value.clone()).map_err(|error| invalid(&format!("{error}: {value}")))?;
    layout.bound(store, RANGES, ranges)?;
    Ok(layout)
}

/// The offline `status ROOT --extent-layout --tier-code DIR` projection.
pub(super) fn offline(run: &mut super::Run<'_>, root: &str, dir: &str) -> Result<Layout> {
    let value = run
        .cmd(vec![
            "status".into(),
            root.into(),
            "--extent-layout".into(),
            "--tier-code".into(),
            dir.into(),
        ])?
        .0;
    Layout::parse(value)
}

/// The flat worker billing, bound to this store.
pub(in crate::check_store::runner::service) fn workers(
    peer: &mut Peer,
    store: [u8; 16],
    head: u64,
) -> Result<Workers> {
    let value = peer.code_workers()?;
    let workers =
        Workers::parse(value.clone()).map_err(|error| invalid(&format!("{error}: {value}")))?;
    workers.bound(store, head)?;
    Ok(workers)
}

/// Join the two RPC samples only when no turn finished between them.
pub(super) fn complete_turn(peer: &mut Peer, store: [u8; 16]) -> Result<(Status, Workers)> {
    let deadline = Instant::now() + WAIT;
    loop {
        let before = status(peer, store)?;
        if before.passes >= 1
            && before.verified_through == RANGES
            && before.passes.checked_mul(RANGES) == Some(before.work.scanned_ranges)
        {
            let observed = workers(peer, store, RANGES)?;
            if status(peer, store)? == before {
                return Ok((before, observed));
            }
        }
        ensure(
            Instant::now() < deadline,
            "missing stable end of batched sweep",
        )?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Poll until the predicate holds, refusing any move backwards.
pub(in crate::check_store::runner::service) fn settled(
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
            "the grouped scrub rewound its own work",
        )?;
        scanned = status.work.scanned_ranges;
        passes = status.passes;
        if ready(&status) {
            return Ok(status);
        }
        ensure(
            Instant::now() < end,
            &format!("the grouped scrub never reached {label}: {status:?}"),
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
        "a holding extent scrub kept working",
    )?;
    Ok(after)
}

/// True when the request was refused: an error reply or a `false` answer,
/// never `true`. A lost connection is not a refusal.
pub(in crate::check_store::runner::service) fn refused(
    peer: &mut Peer,
    request: Value,
) -> Result<bool> {
    match peer.rpc(request.clone()) {
        Ok(Value::Bool(false)) => Ok(true),
        Ok(other) => Err(invalid(&format!("a refused {request} answered {other}"))),
        Err(error) if error.to_string().contains("service error") => Ok(true),
        Err(error) => Err(error),
    }
}

/// The foreground coded status, bound to one available mask.
pub(super) fn live(peer: &mut Peer, store: [u8; 16], mask: u8) -> Result<tier_code::Status> {
    let live = tier_code::Status::parse(peer.tier_code()?)?;
    live.bound(store)?;
    ensure(
        live.enabled && live.shards == tier_code::ROLES && live.available_mask == mask,
        &format!("the foreground coding is not the four-group pool with mask {mask:02x}"),
    )?;
    Ok(live)
}

/// The mask of a binding that withholds one whole group.
pub(super) fn withheld_mask(group: u8) -> u8 {
    !(3 << (2 * group))
}

/// The documented refusal request of one held group.
pub(super) fn request(group: u64) -> Value {
    json!({"op": "code_scrub_return", "group": group})
}

/// Every regular file of one slot directory.
pub(super) fn files(dir: &str, slot: u8) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(super::slot_path(dir, slot))? {
        let entry = entry?;
        ensure(
            entry.file_type()?.is_file(),
            "a coded slot holds a directory",
        )?;
        files.push(entry.path());
    }
    Ok(files)
}

/// The files and bytes one complete coded binding really holds, per slot.
pub(super) struct Walk {
    pub slots: [u64; 8],
    pub bytes: [u64; 8],
}

impl Walk {
    pub(super) fn files(&self) -> u64 {
        self.slots.iter().sum()
    }

    pub(super) fn total(&self) -> u64 {
        self.bytes.iter().sum()
    }
}

pub(super) fn walk(dir: &str) -> Result<Walk> {
    let mut walked = Walk {
        slots: [0; 8],
        bytes: [0; 8],
    };
    for slot in 0..8u8 {
        for path in files(dir, slot)? {
            let meta = std::fs::metadata(&path)?;
            walked.slots[usize::from(slot)] += 1;
            walked.bytes[usize::from(slot)] += meta.len();
        }
    }
    Ok(walked)
}

/// One grouped extent bind of `width` with the optional scrub, batch and lanes.
pub(in crate::check_store::runner::service) fn launch<'a>(
    policy: &'a Tier,
    width: Option<usize>,
    scrub: Option<u64>,
    batch: usize,
    lanes: usize,
) -> ExtentLaunch<'a> {
    ExtentLaunch {
        policy,
        width,
        mode: None,
        scrub,
        batch,
        lanes,
        reflink: false,
    }
}

/// Start one grouped extent binding and check the store it opened.
pub(in crate::check_store::runner::service) fn grouped(
    run: &super::Run<'_>,
    root: &str,
    f: &super::Fixture,
    dir: &str,
    launch: ExtentLaunch<'_>,
    log: &str,
) -> Result<crate::check_store::runner::service::Host> {
    crate::check_store::runner::service::Host::grouped_extents(
        run,
        root,
        f.store,
        Path::new(dir),
        launch,
        log,
    )
}

/// Poll the durable routed prefix until it covers every sealed range.
pub(super) fn wait_routed(
    peer: &mut Peer,
    store: [u8; 16],
    target: u64,
) -> Result<crate::check_store::placement::Reported> {
    super::super::placement::wait_routed(peer, store, target)
}

/// Every grouped file name in one slot directory.
pub(super) fn names(dir: &str, slot: u8) -> Result<Vec<String>> {
    files(dir, slot)?
        .into_iter()
        .map(|path| {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| invalid("a grouped file name is not UTF-8"))?;
            let stem = name
                .strip_suffix(".qex")
                .ok_or_else(|| invalid("a grouped file has no .qex suffix"))?;
            ensure(
                stem.len() == 64 && stem.bytes().all(|b| b.is_ascii_hexdigit()),
                "a grouped file name is not a lowercase extent digest",
            )?;
            Ok(stem.to_owned())
        })
        .collect()
}

/// Remove every file of one group's two slots, leaving both directories.
pub(in crate::check_store::runner::service) fn empty_group(dir: &str, group: u8) -> Result<u64> {
    let mut removed = 0;
    for slot in [2 * group, 2 * group + 1] {
        for path in files(dir, slot)? {
            std::fs::remove_file(path)?;
            removed += 1;
        }
    }
    ensure(removed > 0, "the emptied group held no file")?;
    Ok(removed)
}

/// Move both slot directories of one group away, so the bind sees them absent.
pub(in crate::check_store::runner::service) fn hide_group(
    run: &super::Run<'_>,
    dir: &str,
    group: u8,
) -> Result<Vec<PathBuf>> {
    let stash = Path::new(&run.session.work).join("extent-held-stash");
    hide_in(dir, group, &stash)
}

pub(in crate::check_store::runner::service) fn hide_in(
    dir: &str,
    group: u8,
    stash: &Path,
) -> Result<Vec<PathBuf>> {
    std::fs::create_dir(stash)?;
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
pub(in crate::check_store::runner::service) fn restore_group(
    dir: &str,
    hidden: &[PathBuf],
) -> Result<()> {
    for path in hidden {
        let name = path
            .file_name()
            .ok_or_else(|| invalid("a hidden slot has no name"))?;
        std::fs::rename(path, Path::new(dir).join(name))?;
    }
    Ok(())
}

/// Replace one file's bytes without changing its length.
pub(super) fn corrupt(path: &Path) -> Result<Vec<u8>> {
    let original = std::fs::read(path)?;
    ensure(!original.is_empty(), "a tampered file would be empty")?;
    let mut bytes = original.clone();
    for byte in bytes.iter_mut().take(8) {
        *byte ^= 0xff;
    }
    ensure(bytes != original, "the tampered file kept its bytes")?;
    std::fs::write(path, &bytes)?;
    Ok(original)
}
