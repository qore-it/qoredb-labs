//! Genuine pool directories, private routed copies and independently checked
//! digest placement for the rotated triplicate checks.
use super::{Fixture, Peer, Result, Run, ensure, invalid, tier_pool};
use crate::check_store::process::sha256_file;
use crate::check_store::runner::support::path_string;
use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(20);

pub(super) fn policy(interval_ms: u64) -> crate::bench_server::protocol::Tier {
    crate::bench_server::protocol::Tier {
        interval_ms,
        paused: false,
    }
}

pub(super) fn paused() -> crate::bench_server::protocol::Tier {
    crate::bench_server::protocol::Tier {
        interval_ms: 25,
        paused: true,
    }
}

pub(super) fn directory(run: &Run<'_>, name: &str) -> Result<String> {
    let path = Path::new(&run.session.work).join(name);
    std::fs::create_dir(&path)?;
    path_string(&path)
}

/// A caller-provisioned pool: exactly eight real `slot-0`..`slot-7` directories.
pub(super) fn pool(run: &Run<'_>, name: &str) -> Result<String> {
    let dir = directory(run, name)?;
    for slot in 0..tier_pool::MEMBERS {
        std::fs::create_dir(Path::new(&dir).join(format!("slot-{slot}")))?;
    }
    Ok(dir)
}

pub(super) fn slot_path(pool: &str, slot: u8) -> PathBuf {
    Path::new(pool).join(format!("slot-{slot}"))
}

fn nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

/// The 32 content-digest bytes carried by one `64-hex.qpk` name.
pub(super) fn digest(name: &str) -> Result<[u8; 32]> {
    let stem = name
        .strip_suffix(".qpk")
        .filter(|stem| stem.len() == 64)
        .ok_or_else(|| invalid(&format!("pool object {name} is not a 64-hex .qpk")))?;
    let mut digest = [0u8; 32];
    for (index, byte) in digest.iter_mut().enumerate() {
        let high = nibble(stem.as_bytes()[2 * index]);
        let low = nibble(stem.as_bytes()[2 * index + 1]);
        *byte = match (high, low) {
            (Some(high), Some(low)) => (high << 4) | low,
            _ => return Err(invalid(&format!("pool object {name} has a bad digest"))),
        };
    }
    Ok(digest)
}

pub(super) fn slots(name: &str) -> Result<[u8; 3]> {
    Ok(tier_pool::slots(&digest(name)?))
}

pub(super) fn sizes(f: &Fixture) -> Vec<u64> {
    f.inventory
        .objects
        .iter()
        .map(|(_, through)| f.inventory.sizes[(through - 1) as usize].1)
        .collect()
}

pub(super) fn size(f: &Fixture, index: usize) -> u64 {
    sizes(f)[index]
}

pub(super) fn names(f: &Fixture) -> Vec<String> {
    f.inventory
        .objects
        .iter()
        .map(|(name, _)| name.clone())
        .collect()
}

/// The entity written by one generated transaction.
pub(super) fn entity(transaction: u64) -> String {
    let keys = ["a", "b", "c"];
    format!("/tierread/{}", keys[(transaction as usize - 1) % 3])
}

/// Every pool entry: slot directories are real, files are regular `.qpk` names.
pub(super) fn files(pool: &str) -> Result<Vec<BTreeMap<String, u64>>> {
    let mut slots: Vec<BTreeMap<String, u64>> =
        (0..tier_pool::MEMBERS).map(|_| BTreeMap::new()).collect();
    let mut seen = 0usize;
    for entry in std::fs::read_dir(pool)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| invalid("pool slot name is not UTF-8"))?;
        let index = name
            .strip_prefix("slot-")
            .and_then(|suffix| suffix.parse::<usize>().ok())
            .filter(|index| *index < slots.len())
            .ok_or_else(|| invalid(&format!("pool directory {name} is not a slot-0..7")))?;
        ensure(
            name == format!("slot-{index}") && entry.path().symlink_metadata()?.is_dir(),
            "a pool slot is not a real directory",
        )?;
        seen += 1;
        for file in std::fs::read_dir(entry.path())? {
            let file = file?;
            let name = file
                .file_name()
                .into_string()
                .map_err(|_| invalid("pool object name is not UTF-8"))?;
            let meta = file.path().symlink_metadata()?;
            ensure(
                meta.is_file() && meta.nlink() == 1 && meta.len() <= 9 * 1024 * 1024,
                "a pool slot holds a non-file entry",
            )?;
            digest(&name)?;
            let (content, length) = sha256_file(&file.path())?;
            ensure(
                content == name.trim_end_matches(".qpk") && length == meta.len() && length > 0,
                "a pool object does not match its own digest or length",
            )?;
            slots[index].insert(name, length);
        }
    }
    ensure(
        seen == slots.len(),
        "the pool does not have eight slot directories",
    )?;
    Ok(slots)
}

/// Independent digest placement of every routed object into its three slots.
pub(super) struct Placement {
    pub slots: u64,
    pub copies: u64,
    pub exact: u64,
    pub siblings: u64,
}

pub(super) fn verify(f: &Fixture, pool: &str) -> Result<Placement> {
    let found = files(pool)?;
    let mut placement = Placement {
        slots: found.len() as u64,
        copies: 0,
        exact: 0,
        siblings: 0,
    };
    for (index, name) in names(f).iter().enumerate() {
        let assigned = slots(name)?;
        let length = size(f, index);
        for slot in 0..tier_pool::MEMBERS {
            match found[slot as usize].get(name) {
                Some(bytes) => {
                    placement.copies += 1;
                    if assigned.contains(&slot) {
                        placement.exact += 1;
                        ensure(
                            *bytes == length,
                            "an assigned pool copy changed its object length",
                        )?;
                    } else {
                        placement.siblings += 1;
                    }
                }
                None => ensure(
                    !assigned.contains(&slot),
                    "an assigned pool slot is missing its object",
                )?,
            }
        }
    }
    ensure(
        placement.copies == placement.exact
            && placement.siblings == 0
            && found.iter().map(BTreeMap::len).sum::<usize>() == placement.copies as usize,
        "a pool object is missing or copied into an unassigned sibling",
    )?;
    Ok(placement)
}

/// A fresh store file plus a fresh copy of the whole routed pool.
pub(super) fn fresh(run: &Run<'_>, root: &str, pool: &str, name: &str) -> Result<(String, String)> {
    let work = Path::new(&run.session.work);
    let store = work.join(name);
    let copy = work.join(format!("{name}-pool"));
    std::fs::create_dir(&store)?;
    std::fs::create_dir(&copy)?;
    std::fs::copy(Path::new(root).join("store.qdb"), store.join("store.qdb"))?;
    for slot in 0..tier_pool::MEMBERS {
        let target = copy.join(format!("slot-{slot}"));
        std::fs::create_dir(&target)?;
        match std::fs::read_dir(slot_path(pool, slot)) {
            Ok(entries) => {
                for entry in entries {
                    let entry = entry?;
                    if entry.file_type()?.is_file() {
                        std::fs::copy(entry.path(), target.join(entry.file_name()))?;
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok((path_string(&store)?, path_string(&copy)?))
}

/// A private copy of one store file; no external state is duplicated.
pub(super) fn store_copy(run: &Run<'_>, root: &str, name: &str) -> Result<String> {
    let store = Path::new(&run.session.work).join(name);
    std::fs::create_dir(&store)?;
    std::fs::copy(Path::new(root).join("store.qdb"), store.join("store.qdb"))?;
    path_string(&store)
}

/// Same names, lengths, inodes and modification times: no copy was rewritten.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Mark {
    length: u64,
    inode: u64,
    mtime: (i64, i64),
}

pub(super) fn marks(pool: &str) -> Result<BTreeMap<(u8, String), Mark>> {
    let mut marks = BTreeMap::new();
    for slot in 0..tier_pool::MEMBERS {
        let entries = std::fs::read_dir(slot_path(pool, slot))?;
        for entry in entries {
            let entry = entry?;
            let meta = entry.path().symlink_metadata()?;
            ensure(
                meta.is_file() && meta.nlink() == 1,
                "a pool mark found a non-file entry",
            )?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| invalid("pool object name is not UTF-8"))?;
            marks.insert(
                (slot, name),
                Mark {
                    length: meta.len(),
                    inode: meta.ino(),
                    mtime: (meta.mtime(), meta.mtime_nsec()),
                },
            );
        }
    }
    Ok(marks)
}

pub(super) fn untouched(
    before: &BTreeMap<(u8, String), Mark>,
    after: &BTreeMap<(u8, String), Mark>,
) -> bool {
    before == after
}

pub(super) fn status(peer: &mut Peer, store: [u8; 16]) -> Result<tier_pool::Status> {
    let status = tier_pool::Status::parse(peer.tier_pool()?)?;
    status.bound(store)?;
    Ok(status)
}

/// Poll for a fully routed, fully copied pool without accepting a stale count.
pub(super) fn wait_copied(peer: &mut Peer, store: [u8; 16]) -> Result<tier_pool::Status> {
    let end = Instant::now() + WAIT;
    let mut last = 0;
    loop {
        let status = status(peer, store)?;
        ensure(
            status.created >= last && status.external_through <= crate::check_store::tier::SEALED,
            "the pool copy prefix rewound or overshot",
        )?;
        last = status.created;
        let wanted = crate::check_store::tier::SEALED_RANGES * u64::from(tier_pool::REPLICAS);
        if status.external_through == crate::check_store::tier::SEALED && status.created == wanted {
            return Ok(status);
        }
        ensure(
            Instant::now() < end,
            "the pool did not copy the routed prefix",
        )?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// One ordinary point probe for the generated history.
pub(super) fn point(f: &Fixture, at: u64, entity: &str) -> serde_json::Value {
    let cut = json_cut(f.store, at);
    serde_json::json!({"op":"point","cut":cut,"entity":entity,"selector":"latest"})
}

fn json_cut(store: [u8; 16], at: u64) -> serde_json::Value {
    serde_json::json!({"store_id":store,"branch":"main","branch_id":store,"sequence":at})
}

pub(super) fn repair(
    run: &mut Run<'_>,
    f: &Fixture,
    root: &str,
    pool: &str,
    extra: Vec<String>,
) -> Result<tier_pool::Repair> {
    let page = balanced(run, f, root, pool, extra, false)?;
    Ok(page.0)
}

/// Return the updated donor load for the next page.
pub(super) fn repair_balanced(
    run: &mut Run<'_>,
    f: &Fixture,
    root: &str,
    pool: &str,
    extra: Vec<String>,
) -> Result<(tier_pool::Repair, [u64; 8])> {
    balanced(run, f, root, pool, extra, true)
}

fn balanced(
    run: &mut Run<'_>,
    f: &Fixture,
    root: &str,
    pool: &str,
    extra: Vec<String>,
    donors: bool,
) -> Result<(tier_pool::Repair, [u64; 8])> {
    let mut args = vec![
        "repair-pool".into(),
        root.into(),
        "--tier-pool".into(),
        pool.into(),
    ];
    args.extend(extra);
    if donors {
        args.extend(["--donors".into(), "balanced".into()]);
    }
    let value = run.cmd(args)?.0;
    let page = if donors {
        tier_pool::Repair::parse_balanced(value)?
    } else {
        tier_pool::Repair::parse(value)?
    };
    page.bound(f.store)?;
    let carried = page.donor_load.unwrap_or([0; 8]);
    Ok((page, carried))
}

/// The offline audit must still count the exact routed transactions and events.
pub(super) fn audit(run: &mut Run<'_>, root: &str, pool: &str) -> Result<(u64, u64)> {
    let value = run
        .cmd(vec![
            "audit".into(),
            root.into(),
            "--after".into(),
            "0".into(),
            "--tier-pool".into(),
            pool.into(),
        ])?
        .0;
    ensure(
        value["transactions"] == crate::check_store::tier::SEALED
            && value["events"] == crate::check_store::tier::SEALED
            && value.get("next") == Some(&serde_json::Value::Null),
        "the routed audit changed transactions or events",
    )?;
    Ok((
        crate::check_store::tier::SEALED,
        crate::check_store::tier::SEALED,
    ))
}
