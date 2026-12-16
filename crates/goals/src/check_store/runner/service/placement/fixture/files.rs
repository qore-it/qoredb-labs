//! Physical placement evidence: slot paths, digests, role files and marks.
use super::{Result, ensure, invalid};
use crate::bench_server::frame_inventory::Inventory;
use crate::check_store::placement::{self, Object, Policy};
use crate::check_store::tier_code;
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub(crate) fn slot_path(dir: &str, slot: u8) -> PathBuf {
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
pub(crate) fn digest(name: &str) -> Result<[u8; 32]> {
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
pub(crate) fn shard(name: &str) -> Result<String> {
    digest(name)?;
    Ok(format!("{}.q42", &name[..64]))
}

/// The routed objects, in zero-based range order, from the digest control.
pub(crate) fn objects(inventory: &Inventory) -> Result<Vec<Object>> {
    let mut objects = Vec::with_capacity(inventory.objects.len());
    for (index, (name, through)) in inventory.objects.iter().enumerate() {
        ensure(
            *through == index as u64 + 1,
            "the control inventory has a gap between sealed ranges",
        )?;
        let (_, length) = inventory
            .sizes
            .get(index)
            .copied()
            .ok_or_else(|| invalid("the control inventory lost a range length"))?;
        objects.push(Object {
            length,
            digest: digest(name)?,
        });
    }
    ensure(
        objects.len() as u64 == placement::RANGES,
        "the control inventory does not hold the fixture ranges",
    )?;
    Ok(objects)
}

/// Every slot and role file of a candidate placement, checked independently.
pub(crate) struct Verified {
    pub names: u64,
    pub files: u64,
    pub bytes: u64,
}

/// Read every expected file at its derived slot, compare it with the control's
/// role bytes and reject any file in an unassigned slot.
pub(crate) fn verify(
    policy: Policy,
    objects: &[Object],
    dir: &str,
    control: &str,
) -> Result<Verified> {
    let placed = placement::derived(policy, objects)?;
    let mut expected: BTreeMap<(u8, String), u64> = BTreeMap::new();
    let mut names = 0u64;
    let mut bytes = 0u64;
    for (index, object) in objects.iter().enumerate() {
        let name = format!("{}.qpk", hex(&object.digest));
        let file = shard(&name)?;
        for role in 0..tier_code::ROLES {
            let group = usize::from(tier_code::group(&object.digest, role));
            let slot = placed.slots[index][group];
            let path = slot_path(dir, slot).join(&file);
            let read = read_piece(&path, object.piece()).map_err(|error| {
                invalid(&format!(
                    "placement {} lost {} in slot {slot}: {error}",
                    policy.label(),
                    file
                ))
            })?;
            let reference = read_piece(
                &slot_path(control, tier_code::role_slot(&object.digest, role)).join(&file),
                object.piece(),
            )?;
            ensure(
                read == reference,
                "a placed shard differs from the same role of the control",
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
            digest(&format!("{}.qpk", stem(&file)?))?;
            ensure(
                found.insert((slot, file.clone())),
                "a coded slot holds a duplicate shard",
            )?;
        }
    }
    ensure(
        found.len() == expected.len() && found.iter().all(|key| expected.contains_key(key)),
        "a shard sits in a slot the policy never assigns",
    )?;
    Ok(Verified {
        names,
        files: found.len() as u64,
        bytes,
    })
}

fn read_piece(path: &std::path::Path, n: u64) -> Result<Vec<u8>> {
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

pub(crate) fn stem(file: &str) -> Result<&str> {
    file.strip_suffix(".q42")
        .filter(|stem| stem.len() == 64)
        .ok_or_else(|| invalid(&format!("coded shard {file} is not a 64-hex .q42")))
}

/// Stable marks: growth must not rewrite a shard that already verified.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Mark {
    length: u64,
    inode: u64,
    mtime: (i64, i64),
}

pub(crate) fn marks(dir: &str) -> Result<BTreeMap<(u8, String), Mark>> {
    let mut marks = BTreeMap::new();
    for slot in 0..tier_code::MEMBERS {
        for entry in std::fs::read_dir(slot_path(dir, slot))? {
            let entry = entry?;
            let meta = entry.path().symlink_metadata()?;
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

/// Every mark of the prefix survives the resumed route unchanged.
pub(crate) fn kept(
    before: &BTreeMap<(u8, String), Mark>,
    after: &BTreeMap<(u8, String), Mark>,
) -> bool {
    before
        .iter()
        .all(|(key, mark)| after.get(key) == Some(mark))
}

pub(crate) fn hex(digest: &[u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}
