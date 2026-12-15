//! Genuine coded slot directories, private routed copies and independent shard
//! verification for the four-group checks.
use super::super::fixture::Fixture;
use super::{Host, Peer, Result, Run, ensure, invalid};
use crate::bench_server::protocol::Tier;
use crate::check_store::{
    process::sha256_file, runner::support::path_string, tier as evidence, tier_code,
};
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(20);

pub(super) fn policy(interval_ms: u64) -> Tier {
    Tier {
        interval_ms,
        paused: false,
    }
}

pub(super) fn paused() -> Tier {
    Tier {
        interval_ms: 25,
        paused: true,
    }
}

fn directory(run: &Run<'_>, name: &str) -> Result<String> {
    let path = Path::new(&run.session.work).join(name);
    std::fs::create_dir(&path)?;
    path_string(&path)
}

/// A caller-provisioned binding: exactly eight real `slot-0`..`slot-7` directories.
pub(super) fn slots(run: &Run<'_>, name: &str) -> Result<String> {
    let dir = directory(run, name)?;
    for slot in 0..tier_code::MEMBERS {
        std::fs::create_dir(Path::new(&dir).join(format!("slot-{slot}")))?;
    }
    Ok(dir)
}

pub(super) fn slot_path(dir: &str, slot: u8) -> PathBuf {
    Path::new(dir).join(format!("slot-{slot}"))
}

fn nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

/// The 32 whole-object digest bytes carried by one `64-hex.qpk` name.
pub(super) fn digest(name: &str) -> Result<[u8; 32]> {
    let stem = name
        .strip_suffix(".qpk")
        .filter(|stem| stem.len() == 64)
        .ok_or_else(|| invalid(&format!("external object {name} is not a 64-hex .qpk")))?;
    let mut digest = [0u8; 32];
    for (index, byte) in digest.iter_mut().enumerate() {
        let high = nibble(stem.as_bytes()[2 * index]);
        let low = nibble(stem.as_bytes()[2 * index + 1]);
        *byte = match (high, low) {
            (Some(high), Some(low)) => (high << 4) | low,
            _ => return Err(invalid(&format!("external object {name} has a bad digest"))),
        };
    }
    Ok(digest)
}

/// The coded shard name of one whole object: the same digest and digit count.
pub(super) fn shard(name: &str) -> Result<String> {
    digest(name)?;
    Ok(format!("{}.q42", &name[..64]))
}

pub(super) fn names(f: &Fixture) -> Vec<String> {
    f.inventory
        .objects
        .iter()
        .map(|(name, _)| name.clone())
        .collect()
}

pub(super) fn sizes(f: &Fixture) -> Vec<u64> {
    f.inventory
        .objects
        .iter()
        .map(|(_, through)| f.inventory.sizes[(through - 1) as usize].1)
        .collect()
}

/// Half-spans of each sealed range, summed over its objects.
pub(super) fn shard_bytes(f: &Fixture) -> [u64; 4] {
    let mut bytes = [0u64; 4];
    for (_, through) in &f.inventory.objects {
        let index = ((through - 1) / evidence::ROWS as u64) as usize;
        bytes[index] += tier_code::piece(f.inventory.sizes[(through - 1) as usize].1);
    }
    bytes
}

/// The entity written by one generated transaction.
/// One shard of an object by the group that holds it.
pub(super) fn group_path(
    f: &Fixture,
    dir: &str,
    index: usize,
    group: u8,
) -> Result<std::path::PathBuf> {
    let name = names(f)
        .get(index)
        .cloned()
        .ok_or_else(|| invalid("object index is outside the inventory"))?;
    let slot = 2 * group + ((digest(&name)?[1] >> group) & 1);
    Ok(slot_path(dir, slot).join(shard(&name)?))
}

pub(super) fn entity(transaction: u64) -> String {
    let keys = ["a", "b", "c"];
    format!("/tierread/{}", keys[(transaction as usize - 1) % 3])
}

fn json_cut(store: [u8; 16], at: u64) -> serde_json::Value {
    serde_json::json!({"store_id":store,"branch":"main","branch_id":store,"sequence":at})
}

/// The probe of one routed object's newest version.
pub(super) fn point(f: &Fixture, at: u64) -> serde_json::Value {
    serde_json::json!({"op":"point","cut":json_cut(f.store, at),"entity":entity(at),"selector":"latest"})
}

/// One probe per routed object: its newest version lives in its own range.
pub(super) fn object_probes(f: &Fixture) -> Vec<serde_json::Value> {
    f.inventory
        .objects
        .iter()
        .map(|(_, through)| point(f, *through))
        .collect()
}

pub(super) fn status(peer: &mut Peer, store: [u8; 16]) -> Result<tier_code::Status> {
    let status = tier_code::Status::parse(peer.tier_code()?)?;
    status.bound(store)?;
    Ok(status)
}

/// Poll for a fully routed, fully written binding without accepting a stale count.
pub(super) fn wait_copied(peer: &mut Peer, store: [u8; 16]) -> Result<tier_code::Status> {
    let end = Instant::now() + WAIT;
    let wanted = evidence::SEALED_RANGES * u64::from(tier_code::ROLES);
    let mut last = 0;
    loop {
        let status = status(peer, store)?;
        ensure(
            status.created >= last && status.external_through <= evidence::SEALED,
            "the coded shard prefix rewound or overshot",
        )?;
        last = status.created;
        if status.external_through == evidence::SEALED && status.created == wanted {
            return Ok(status);
        }
        ensure(
            Instant::now() < end,
            "the coded binding did not write every shard",
        )?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A private copy of one store file.
pub(super) fn store_copy(run: &Run<'_>, source: &str, name: &str) -> Result<String> {
    let store = Path::new(&run.session.work).join(name);
    std::fs::create_dir(&store)?;
    std::fs::copy(Path::new(source).join("store.qdb"), store.join("store.qdb"))?;
    path_string(&store)
}

/// A fresh store file plus a fresh copy of the whole shard binding.
pub(super) fn fresh(run: &Run<'_>, root: &str, dir: &str, name: &str) -> Result<(String, String)> {
    let store = store_copy(run, root, name)?;
    let copy = slots(run, &format!("{name}-code"))?;
    for slot in 0..tier_code::MEMBERS {
        for entry in std::fs::read_dir(slot_path(dir, slot))? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                std::fs::copy(entry.path(), slot_path(&copy, slot).join(entry.file_name()))?;
            }
        }
    }
    Ok((store, copy))
}

/// The shards written for the whole inventory.
pub(super) fn shards(f: &Fixture) -> u64 {
    names(f).len() as u64 * u64::from(tier_code::ROLES)
}

/// Independent encoding and placement of every routed object.
pub(super) struct Placement {
    pub shards: u64,
    pub exact: u64,
    pub siblings: u64,
    pub files: BTreeSet<(u8, String)>,
}

/// Every shard is recomputed from the legacy whole object and compared byte for
/// byte; names, lengths and group slots are checked independently.
pub(super) fn verify(f: &Fixture, dir: &str) -> Result<Placement> {
    let mut found: BTreeMap<(u8, String), u64> = BTreeMap::new();
    for slot in 0..tier_code::MEMBERS {
        let path = slot_path(dir, slot);
        ensure(
            path.symlink_metadata()?.is_dir(),
            "a coded slot is not a real directory",
        )?;
        for entry in std::fs::read_dir(&path)? {
            let entry = entry?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| invalid("coded shard name is not UTF-8"))?;
            let meta = entry.path().symlink_metadata()?;
            let stem = name
                .strip_suffix(".q42")
                .filter(|stem| stem.len() == 64)
                .ok_or_else(|| invalid(&format!("coded shard {name} is not a 64-hex .q42")))?;
            ensure(
                meta.is_file() && meta.nlink() == 1 && meta.len() > 0,
                "a coded slot holds a non-file entry",
            )?;
            digest(&format!("{stem}.qpk"))?;
            found.insert((slot, name), meta.len());
        }
    }
    let mut placement = Placement {
        shards: 0,
        exact: 0,
        siblings: 0,
        files: found.keys().cloned().collect(),
    };
    for (index, name) in names(f).iter().enumerate() {
        let length = sizes(f)[index];
        let path = Path::new(&f.dir).join(name);
        let (content, read) = sha256_file(&path)?;
        ensure(
            read == length && content == name[..64],
            "the legacy object does not match its own name or length",
        )?;
        let legacy = std::fs::read(&path)?;
        let encoded = tier_code::encode(&legacy);
        let digest = digest(name)?;
        for role in 0..tier_code::ROLES {
            let slot = tier_code::role_slot(&digest, role);
            let file = shard(name)?;
            let bytes = std::fs::read(slot_path(dir, slot).join(&file))
                .map_err(|error| invalid(&format!("role {role} of {name} is missing: {error}")))?;
            placement.shards += 1;
            ensure(
                bytes == encoded[role as usize] && bytes.len() as u64 == tier_code::piece(length),
                "a coded shard does not carry the independent encoding of its object",
            )?;
            placement.exact += 1;
        }
    }
    for (slot, name) in &placement.files {
        let digest = digest(&format!("{}.qpk", &name[..64]))?;
        if (0..tier_code::ROLES).all(|role| tier_code::role_slot(&digest, role) != *slot) {
            placement.siblings += 1;
        }
    }
    ensure(
        placement.exact == placement.shards
            && placement.siblings == 0
            && placement.files.len() as u64 == placement.shards,
        "a coded shard is missing or copied into an unassigned sibling",
    )?;
    Ok(placement)
}

/// Same names, lengths, inodes and modification times: no shard was rewritten.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Mark {
    length: u64,
    inode: u64,
    mtime: (i64, i64),
}

pub(super) fn marks(dir: &str) -> Result<BTreeMap<(u8, String), Mark>> {
    let mut marks = BTreeMap::new();
    for slot in 0..tier_code::MEMBERS {
        for entry in std::fs::read_dir(slot_path(dir, slot))? {
            let entry = entry?;
            let meta = entry.path().symlink_metadata()?;
            ensure(
                meta.is_file() && meta.nlink() == 1,
                "a coded mark found a non-file entry",
            )?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| invalid("coded shard name is not UTF-8"))?;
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

/// The exact `repair-code` page reply for one bounded pass.
pub(super) fn repair(
    run: &mut Run<'_>,
    f: &Fixture,
    root: &str,
    dir: &str,
    extra: Vec<String>,
) -> Result<tier_code::Repair> {
    let mut args = vec![
        "repair-code".into(),
        root.into(),
        "--tier-code".into(),
        dir.into(),
    ];
    args.extend(extra);
    let page = tier_code::Repair::parse(run.cmd(args)?.0)?;
    page.bound(f.store)?;
    Ok(page)
}

/// The offline audit must still count the exact routed transactions and events.
pub(super) fn audit(run: &mut Run<'_>, root: &str, dir: &str) -> Result<(u64, u64)> {
    let value = run
        .cmd(vec![
            "audit".into(),
            root.into(),
            "--after".into(),
            "0".into(),
            "--tier-code".into(),
            dir.into(),
        ])?
        .0;
    ensure(
        value["transactions"] == evidence::SEALED
            && value["events"] == evidence::SEALED
            && value.get("next") == Some(&serde_json::Value::Null),
        "the coded audit changed transactions or events",
    )?;
    Ok((evidence::SEALED, evidence::SEALED))
}

/// One object probe compared with independent replay.
pub(super) fn read_object(peer: &mut Peer, f: &Fixture, index: usize) -> Result<()> {
    let probe = object_probes(f)
        .get(index)
        .cloned()
        .ok_or_else(|| invalid("object index is outside the inventory"))?;
    let expected = f.history.expected(&probe)?;
    ensure(
        peer.rpc(probe)? == expected,
        "a coded read changed its answer",
    )
}

/// The coded binding of a fresh store, ready to serve.
pub(super) fn host(
    run: &mut Run<'_>,
    root: &str,
    f: &Fixture,
    dir: &str,
    log: &str,
) -> Result<Host> {
    Host::coded(run, root, f.store, Path::new(dir), &paused(), None, log)
}
