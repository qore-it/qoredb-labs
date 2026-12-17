//! Derive all three physical layouts and sparse costs from the individual files.

use crate::bench_server::frame_inventory::{Inventory, extents};
use qoredb_goals::GoalError;
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

mod check;
mod code;
mod control;
mod reserve;
pub(super) use reserve::check_reserve;

#[cfg(test)]
#[path = "oracle/tests.rs"]
mod tests;

/// Slowest accepted external position width, matching the tier object limit.
const POSITION_MAX: u64 = 9 * 1024 * 1024;

/// One control range in external order.
pub(super) struct Object {
    pub digest: [u8; 32],
    pub length: u64,
}

/// Expected coded media plus the charges derived from one point per position.
pub(super) struct Plan {
    /// Relative `slot-i/NAME` paths and their exact bytes.
    pub files: BTreeMap<PathBuf, Vec<u8>>,
    /// Directed bytes between every pair of slots in different groups.
    pub links: Vec<Vec<u64>>,
    /// Physical slot of each role, per range.
    pub roles: Vec<Vec<usize>>,
    /// Bytes one group holds for the whole history.
    pub group_bytes: u64,
    /// Outward rounded sparse bytes for one point per external position.
    pub point_bytes: u64,
    /// Shard reads for those same points, anchors included.
    pub point_reads: u64,
    /// Extent ordinal of each coded file.
    pub file_units: BTreeMap<PathBuf, usize>,
    /// Ranges per extent, in order.
    pub(super) counts: Vec<usize>,
    /// Control identity of each range, in external order.
    pub(super) objects: Vec<Object>,
}

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("coded domain oracle: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

fn checked(value: Option<u64>) -> Result<u64, GoalError> {
    value.ok_or_else(|| invalid("charge overflow"))
}

/// The 32 byte identity of a `<hex>.qpk` control range name.
pub(super) fn hex_digest(name: &str) -> Result<[u8; 32], GoalError> {
    let hex = name
        .strip_suffix(".qpk")
        .ok_or_else(|| invalid("malformed control range name"))?;
    digest_bytes(hex)
}

pub(super) fn digest_bytes(hex: &str) -> Result<[u8; 32], GoalError> {
    ensure(
        hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()),
        "malformed digest",
    )?;
    let mut digest = [0u8; 32];
    for (byte, pair) in digest.iter_mut().zip(hex.as_bytes().as_chunks::<2>().0) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).expect("ascii hex"), 16)
            .map_err(|_| invalid("malformed control range name"))?;
    }
    Ok(digest)
}

/// The suffix of one coded extent for `groups` groups.
fn suffix(groups: usize) -> &'static str {
    match groups {
        4 => ".qex",
        5 => ".qd5",
        _ => ".qd6",
    }
}

/// Least loaded of the two slots in `group`, ties to the lower slot.
fn pick(links: &[Vec<u64>], chosen: &[usize], group: usize) -> usize {
    [2 * group, 2 * group + 1]
        .into_iter()
        .min_by_key(|&slot| {
            let mut incident = chosen
                .iter()
                .map(|name| links[*name][slot])
                .collect::<Vec<_>>();
            incident.sort_unstable_by(|a, b| b.cmp(a));
            incident
        })
        .expect("two slots per group")
}

/// One slot per group: the four control bits, then the least loaded slot.
fn place(
    links: &[Vec<u64>],
    retained: &[usize; 4],
    digest: &[u8; 32],
    groups: usize,
) -> Result<Vec<usize>, GoalError> {
    let d0 = usize::from(digest[0]);
    let mut bits: [Option<usize>; 4] = [None; 4];
    for (role, &slot) in retained.iter().enumerate() {
        let group = (d0 + role) % 4;
        ensure(
            slot < 8 && slot / 2 == group && bits[group].replace(slot % 2).is_none(),
            "control slot outside its coded group",
        )?;
    }
    let mut chosen = bits
        .iter()
        .enumerate()
        .map(|(group, bit)| 2 * group + bit.expect("one control row per group"))
        .collect::<Vec<_>>();
    while chosen.len() < groups {
        let slot = pick(links, &chosen, chosen.len());
        chosen.push(slot);
    }
    Ok(chosen)
}

/// Derive the whole coded history from the verified individual control.
pub(super) fn build(
    inv: &Inventory,
    individual: &std::path::Path,
    counts: &[usize],
    groups: usize,
) -> Result<Plan, GoalError> {
    ensure(
        (4..=6).contains(&groups),
        "only 4, 5 and 6 coded groups are supported",
    )?;
    let k = groups - 2;
    ensure(code::complete(k), "coded rows are not a k-of-n basis")?;
    ensure(
        individual.symlink_metadata()?.is_dir(),
        "control must be a real directory",
    )?;
    ensure(
        inv.sizes.len() == inv.frames.len() && !inv.sizes.is_empty(),
        "incomplete control frames",
    )?;
    let objects = extents::originals(inv);
    ensure(
        !objects.is_empty() && objects.len() == inv.code_slots.len(),
        "incomplete control inventory",
    )?;
    let names = extents::plan(&objects, &inv.code_slots, counts)?;
    ensure(names.len() == counts.len(), "extent plan mismatch")?;

    let slots_per_extent = 2 * groups;
    let mut links = vec![vec![0u64; slots_per_extent]; slots_per_extent];
    let mut roles = Vec::with_capacity(objects.len());
    let mut identity = Vec::with_capacity(objects.len());
    let mut buffered: BTreeMap<(usize, usize), Vec<u8>> = BTreeMap::new();
    let mut group_bytes = 0u64;
    let mut extent = 0usize;
    let mut used = 0usize;
    for (index, (name, length)) in objects.iter().enumerate() {
        ensure(extent < counts.len(), "extent overflow")?;
        if used == counts[extent] {
            extent += 1;
            used = 0;
        }
        ensure(extent < counts.len(), "extent overflow")?;
        let raw = control::object(inv, individual, index)?;
        ensure(raw.len() as u64 == *length, "control object length changed")?;
        let digest = hex_digest(name)?;
        let rows = code::encode(&raw, k);
        let piece = code::piece(*length, k);
        ensure(
            rows.len() == groups && rows.iter().all(|row| row.len() as u64 == piece),
            "coded row length mismatch",
        )?;
        let slots = place(&links, &inv.code_slots[index], &digest, groups)?;
        let assigned: Vec<usize> = (0..groups)
            .map(|role| slots[(usize::from(digest[0]) + role) % groups])
            .collect();
        ensure(
            assigned
                .iter()
                .enumerate()
                .all(|(role, slot)| slot / 2 == (usize::from(digest[0]) + role) % groups),
            "role outside its coded group",
        )?;
        if groups == 4 {
            ensure(
                assigned.as_slice() == inv.code_slots[index].as_slice(),
                "four-group media must reproduce the verified control",
            )?;
        }
        for (role, &slot) in assigned.iter().enumerate() {
            buffered
                .entry((extent, slot))
                .or_default()
                .extend_from_slice(&rows[role]);
        }
        for &source in &slots {
            for &target in &slots {
                if source != target {
                    links[source][target] = checked(links[source][target].checked_add(piece))?;
                }
            }
        }
        group_bytes = checked(group_bytes.checked_add(piece))?;
        roles.push(assigned);
        identity.push(Object {
            digest,
            length: *length,
        });
        used += 1;
    }
    ensure(extent + 1 == counts.len(), "unclaimed extents")?;

    let stem = |extent: usize| -> Result<String, GoalError> {
        let name = &names[extent].name;
        ensure(
            name.len() == 68 && name.ends_with(".qex"),
            "unexpected extent name",
        )?;
        Ok(name[..64].to_owned())
    };
    let mut files = BTreeMap::new();
    let mut file_units = BTreeMap::new();
    for ((extent, slot), bytes) in buffered {
        ensure(!bytes.is_empty(), "empty coded file")?;
        let relative = PathBuf::from(format!("slot-{slot}/{}{}", stem(extent)?, suffix(groups)));
        ensure(
            files.insert(relative.clone(), bytes).is_none()
                && file_units.insert(relative, extent).is_none(),
            "duplicate coded path",
        )?;
    }
    let (point_bytes, point_reads) = points(inv, k)?;
    Ok(Plan {
        files,
        links,
        roles,
        group_bytes,
        point_bytes,
        point_reads,
        file_units,
        counts: counts.to_vec(),
        objects: identity,
    })
}

/// One point per external position: k shard spans, plus the anchor's spans.
fn points(inv: &Inventory, k: usize) -> Result<(u64, u64), GoalError> {
    let mut bytes = 0u64;
    let mut reads = 0u64;
    let mut frame = 0usize;
    for (_, through) in &inv.objects {
        let end = usize::try_from(*through).map_err(|_| invalid("unbounded control range"))?;
        ensure(
            end > frame && end <= inv.sizes.len(),
            "control range is not consecutive",
        )?;
        let rows = end - frame;
        let mut offsets = Vec::with_capacity(rows + 1);
        let mut at = 0u64;
        for (size, _) in &inv.sizes[frame..end] {
            ensure(
                (1..=POSITION_MAX).contains(size),
                "unbounded external position",
            )?;
            offsets.push(at);
            at = checked(at.checked_add(*size))?;
        }
        offsets.push(at);
        let trailer = 80 + 4 * rows as u64;
        ensure(
            at == inv.sizes[end - 1].1 - trailer,
            "positions do not cover the range body",
        )?;
        let first = *through - rows as u64 + 1;
        let span = |low: u64, high: u64| -> u64 {
            let k = k as u64;
            high.div_ceil(k) - low / k
        };
        for local in 0..rows {
            let mut spans = 1u64;
            let mut shards = span(offsets[local], offsets[local + 1]);
            if let Some(anchor) = inv.frames[frame + local].anchor {
                let index = anchor
                    .checked_sub(first)
                    .and_then(|index| usize::try_from(index).ok())
                    .ok_or_else(|| invalid("anchor outside the range"))?;
                ensure(index < local, "anchor is not an earlier position")?;
                shards = checked(shards.checked_add(span(offsets[index], offsets[index + 1])))?;
                spans += 1;
            }
            bytes = checked(bytes.checked_add(checked((k as u64).checked_mul(shards))?))?;
            reads = checked(
                reads.checked_add(
                    (k as u64)
                        .checked_mul(spans)
                        .ok_or_else(|| invalid("charge overflow"))?,
                ),
            )?;
        }
        frame = end;
    }
    ensure(frame == inv.sizes.len(), "unclaimed control positions")?;
    Ok((bytes, reads))
}

impl Plan {
    /// Check the complete coded inventory on disk and return its allocated bytes.
    ///
    /// Every slot directory, file name, length, byte, inode and link count is
    /// checked, every object is rebuilt from a rotating k-row basis and matched
    /// against its control digest, and every parity row is re-derived. Nothing
    /// is accepted from a directory listing alone.
    pub(super) fn verify(&self, tier: &Path) -> Result<u64, GoalError> {
        let groups = self.links.len() / 2;
        ensure(
            (4..=6).contains(&groups) && self.links.iter().all(|row| row.len() == 2 * groups),
            "invalid link matrix",
        )?;
        let k = groups - 2;
        let slots = 2 * groups;
        ensure(
            self.roles.len() == self.objects.len()
                && self.counts.iter().sum::<usize>() == self.objects.len()
                && self.file_units.keys().eq(self.files.keys())
                && self
                    .file_units
                    .values()
                    .all(|unit| *unit < self.counts.len()),
            "invalid plan inventory",
        )?;
        let mut expected: BTreeMap<usize, BTreeSet<&str>> = BTreeMap::new();
        for relative in self.files.keys() {
            let (slot, name) = check::split(relative)?;
            ensure(
                slot < slots && expected.entry(slot).or_default().insert(name),
                "invalid coded path",
            )?;
        }
        let root = tier.symlink_metadata()?;
        ensure(root.is_dir(), "tier root must be a real directory")?;
        let mut inodes = BTreeSet::from([(root.dev(), root.ino())]);
        let mut directories = BTreeSet::new();
        for entry in std::fs::read_dir(tier)? {
            let entry = entry?;
            let name = entry.file_name();
            let meta = entry.path().symlink_metadata()?;
            ensure(
                inodes.insert((meta.dev(), meta.ino())),
                "aliased tier entry",
            )?;
            if name == "domain.json" {
                ensure(
                    meta.is_file() && meta.nlink() == 1,
                    "domain marker must be an unlinked regular file",
                )?;
                continue;
            }
            let slot = name
                .to_str()
                .and_then(|name| name.strip_prefix("slot-"))
                .and_then(|slot| slot.parse::<usize>().ok())
                .filter(|slot| *slot < slots);
            let slot = slot.ok_or_else(|| invalid("unexpected tier root entry"))?;
            ensure(
                meta.is_dir() && directories.insert(slot),
                "invalid coded slot directory",
            )?;
        }
        ensure(directories.len() == slots, "missing coded slot directory")?;

        let mut allocated = 0u64;
        for slot in 0..slots {
            let directory = tier.join(format!("slot-{slot}"));
            let empty = BTreeSet::new();
            let wanted = expected.get(&slot).unwrap_or(&empty);
            let mut found = BTreeSet::new();
            for entry in std::fs::read_dir(&directory)? {
                let entry = entry?;
                let meta = entry.path().symlink_metadata()?;
                ensure(
                    meta.is_file() && meta.nlink() == 1 && inodes.insert((meta.dev(), meta.ino())),
                    "unexpected, linked or unsafe coded file",
                )?;
                let name = entry
                    .file_name()
                    .to_str()
                    .map(str::to_owned)
                    .ok_or_else(|| invalid("non-UTF-8 coded file name"))?;
                ensure(
                    wanted.contains(name.as_str()) && found.insert(name.clone()),
                    "unexpected or duplicate coded file",
                )?;
                let relative = PathBuf::from(format!("slot-{slot}/{name}"));
                let bytes = self
                    .files
                    .get(&relative)
                    .ok_or_else(|| invalid("unmapped coded file"))?;
                ensure(
                    meta.len() == bytes.len() as u64,
                    "coded file length mismatch",
                )?;
                allocated = checked(allocated.checked_add(meta.blocks() * 512))?;
            }
            ensure(found.len() == wanted.len(), "missing coded file")?;
        }
        self.replay(tier, groups, k)?;
        Ok(allocated)
    }
}
