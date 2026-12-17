//! Independent packed container derivation: physical bytes, lengths and witness root.
use super::*;
use crate::bench_domains::oracle::{Plan, digest_bytes};
use qoredb_goals::canonical::sha256_hex;
use sha2::{Digest, Sha256};
use std::ops::Range;

#[cfg(test)]
#[path = "shape/tests.rs"]
mod tests;

const GROUPS: usize = 4;
const SLOTS: usize = 8;
/// Complete original extents one container may hold.
const EXTENTS: usize = 32;
/// Original ranges one container may hold.
const RANGES: u64 = 128;
/// Packed bytes one group may hold.
const GROUP_BYTES: u64 = 8 * 1024 * 1024;
/// Address units one original range contributes.
const KEY: u64 = 6;
/// Route bytes of one original extent, before its proof.
const ROW: u64 = 120;
/// One sibling digest per tree level.
const PROOF: u64 = 32;
/// Serialized packed address of one original extent.
const WITNESS: usize = 84;
const LEAF: &[u8] = b"QoreDB/leaf/v1";
const NODE: &[u8] = b"QoreDB/node/v1";
const ROOT: &[u8] = b"QPH1";

/// One derived container layout.
pub(super) struct Shape {
    /// Relative packed paths and their exact lane bytes.
    pub files: BTreeMap<PathBuf, Vec<u8>>,
    /// Original extent ordinals of every container, in order.
    pub packs: Vec<Range<usize>>,
    /// Whole packed slot lengths of every container.
    pub lengths: Vec<[usize; SLOTS]>,
    /// Lowercase hex root over the packed addresses.
    pub root: String,
    /// Route bytes across every original extent; the header is separate.
    pub row_bytes: u64,
    /// Packed lane bytes per slot and lane.
    pub slot_bytes: [[u64; SLOTS]; SLOTS],
}

/// One original range: its coded row length and its four assigned slots.
struct Original {
    piece: usize,
    slots: [usize; GROUPS],
}

/// One original extent: its ranges, its slot files and its packed address.
struct Extent<'a> {
    index: usize,
    after: u64,
    through: u64,
    id: [u8; 32],
    ranges: Vec<Original>,
    files: [Option<&'a [u8]>; SLOTS],
    lengths: [usize; SLOTS],
    bytes: u64,
}

/// One derived container over its original extents.
struct Pack<'a> {
    after: u64,
    through: u64,
    lengths: [usize; SLOTS],
    priors: &'a [[usize; SLOTS]],
    members: &'a [Extent<'a>],
}

/// An original row found for one extent and slot, with its row identity.
type Rows<'a> = BTreeMap<(usize, usize), (&'a [u8], [u8; 32])>;

fn add(left: usize, right: usize) -> Result<usize> {
    left.checked_add(right)
        .ok_or_else(|| invalid("packed container overflow"))
}

/// Lane bytes of a slot file before position `at`.
fn before(at: usize, lane: usize, lanes: usize) -> usize {
    at.saturating_sub(lane).div_ceil(lanes)
}

/// Strided bytes of `[offset, offset + length)` in `lane`.
fn strided(offset: usize, length: usize, lanes: usize, lane: usize) -> usize {
    before(offset + length, lane, lanes) - before(offset, lane, lanes)
}

/// The packed shape and witness root of the verified four-group plan.
pub(super) fn derive(
    a: &Arm<'_>,
    generation: &str,
    lanes: usize,
    contiguous: bool,
) -> Result<Shape> {
    ensure(a.groups == GROUPS, "packed containers hold four groups")?;
    shape(&a.plan, generation, lanes, contiguous)
}

fn shape(plan: &Plan, generation: &str, lanes: usize, contiguous: bool) -> Result<Shape> {
    ensure(
        matches!(lanes, 1 | 4 | 8),
        "packed containers need one, four or eight lanes",
    )?;
    let generation = digest_bytes(generation)?;
    let extents = inventory(plan)?;
    let packs = containers(&extents)?;
    let mut out = Shape {
        files: BTreeMap::new(),
        packs: Vec::with_capacity(packs.len()),
        lengths: Vec::with_capacity(packs.len()),
        root: String::new(),
        row_bytes: row_bytes(extents.len())?,
        slot_bytes: [[0; SLOTS]; SLOTS],
    };
    let mut leaves = Vec::with_capacity(extents.len());
    for range in &packs {
        let members = &extents[range.clone()];
        let mut lengths = [0usize; SLOTS];
        let mut contents: [Vec<u8>; SLOTS] = std::array::from_fn(|_| Vec::new());
        let mut priors = Vec::with_capacity(members.len());
        for extent in members {
            priors.push(lengths);
            for (slot, file) in extent.files.iter().enumerate() {
                let Some(file) = file else {
                    continue;
                };
                ensure(
                    file.len() == extent.lengths[slot],
                    "packed extent row differs from its length",
                )?;
                lengths[slot] = add(lengths[slot], file.len())?;
                contents[slot].extend_from_slice(file);
            }
        }
        for (slot, file) in contents.iter().enumerate() {
            ensure(
                file.len() == lengths[slot],
                "packed container does not cover its extents",
            )?;
        }
        let pack = Pack {
            after: members[0].after,
            through: members.last().expect("nonempty container").through,
            lengths,
            priors: &priors,
            members,
        };
        for (extent, prior) in pack.members.iter().zip(pack.priors) {
            let address = address(pack.after, pack.through, prior, &pack.lengths)?;
            leaves.push(leaf(extent, &address)?);
        }
        for (slot, file) in contents.iter().enumerate() {
            emit(&mut out, &pack, slot, file, lanes, contiguous)?;
        }
        out.packs.push(range.clone());
        out.lengths.push(pack.lengths);
    }
    ensure(
        leaves.len() == extents.len(),
        "packed witness omits an original extent",
    )?;
    let mut root = Vec::with_capacity(ROOT.len() + 32 + 32);
    root.extend_from_slice(ROOT);
    root.extend_from_slice(&generation);
    root.extend_from_slice(&tree(leaves));
    out.root = sha256_hex(&root);
    Ok(out)
}

/// Resolve every original range and extent, with its rows and slot files.
fn inventory(plan: &Plan) -> Result<Vec<Extent<'_>>> {
    let ranges = plan.objects.len();
    let extents = plan.counts.len();
    ensure((1..=4096).contains(&extents), "invalid packed extent count")?;
    ensure(
        ranges == plan.roles.len()
            && plan.counts.iter().all(|count| *count > 0)
            && plan.counts.iter().sum::<usize>() == ranges,
        "packed extent counts do not cover the ranges",
    )?;
    ensure(
        plan.files.keys().eq(plan.file_units.keys()),
        "packed extent files disagree with their units",
    )?;
    let mut found: Rows<'_> = BTreeMap::new();
    for (path, bytes) in &plan.files {
        let slot = slot_of(path)?;
        let extent = *plan
            .file_units
            .get(path)
            .ok_or_else(|| invalid("unmapped packed extent file"))?;
        ensure(
            extent < extents,
            "packed extent file is outside the inventory",
        )?;
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| invalid("invalid packed extent name"))?;
        let hex = name
            .strip_suffix(".qex")
            .ok_or_else(|| invalid("packed extent file is not a four-group row"))?;
        let id = digest_bytes(hex)?;
        ensure(
            found
                .insert((extent, slot), (bytes.as_slice(), id))
                .is_none(),
            "duplicate packed extent file",
        )?;
    }
    let mut pieces = Vec::with_capacity(ranges);
    let mut slots = Vec::with_capacity(ranges);
    for index in 0..ranges {
        let length = plan.objects[index].length;
        ensure(length > 0, "empty packed range")?;
        let piece =
            usize::try_from(length.div_ceil(2)).map_err(|_| invalid("unbounded packed range"))?;
        let roles = &plan.roles[index];
        ensure(
            roles.len() == GROUPS,
            "a packed range needs one slot per group",
        )?;
        let mut assigned = [0usize; GROUPS];
        let mut seen = [false; GROUPS];
        for (role, &slot) in roles.iter().enumerate() {
            ensure(
                slot < SLOTS && !seen[slot / 2],
                "a packed range assigns two slots to one group",
            )?;
            seen[slot / 2] = true;
            assigned[role] = slot;
        }
        ensure(
            seen.iter().all(|seen| *seen),
            "packed range is missing a coded group",
        )?;
        pieces.push(piece);
        slots.push(assigned);
    }
    let mut out = Vec::with_capacity(extents);
    let mut first = 0usize;
    let mut prior = 0u64;
    for (index, &count) in plan.counts.iter().enumerate() {
        let after = prior
            .checked_mul(KEY)
            .ok_or_else(|| invalid("packed address overflow"))?;
        prior = prior
            .checked_add(count as u64)
            .ok_or_else(|| invalid("packed range count overflow"))?;
        let through = prior
            .checked_mul(KEY)
            .ok_or_else(|| invalid("packed address overflow"))?;
        let mut ranges = Vec::with_capacity(count);
        let mut lengths = [0usize; SLOTS];
        let mut bytes = 0u64;
        let mut used = [false; SLOTS];
        for range in first..first + count {
            let piece = pieces[range];
            ranges.push(Original {
                piece,
                slots: slots[range],
            });
            bytes = bytes
                .checked_add(piece as u64)
                .ok_or_else(|| invalid("packed extent byte overflow"))?;
            for &slot in &slots[range] {
                lengths[slot] = add(lengths[slot], piece)?;
                used[slot] = true;
            }
        }
        for group in 0..GROUPS {
            ensure(
                (lengths[2 * group] as u64) + (lengths[2 * group + 1] as u64) == bytes,
                "packed extent groups differ in size",
            )?;
        }
        let mut files: [Option<&[u8]>; SLOTS] = [None; SLOTS];
        let mut id = None;
        for slot in 0..SLOTS {
            match (used[slot], found.remove(&(index, slot))) {
                (false, None) => {}
                (true, Some((row, digest))) => {
                    ensure(
                        row.len() == lengths[slot],
                        "packed extent row length differs from its ranges",
                    )?;
                    ensure(
                        *id.get_or_insert(digest) == digest,
                        "packed extent files differ in identity",
                    )?;
                    files[slot] = Some(row);
                }
                (true, None) => return Err(invalid("packed extent is missing a slot file")),
                (false, Some(_)) => return Err(invalid("packed extent has an unused slot file")),
            }
        }
        out.push(Extent {
            index,
            after,
            through,
            id: id.expect("checked extent identity"),
            ranges,
            files,
            lengths,
            bytes,
        });
        first += count;
    }
    ensure(found.is_empty(), "packed extent files are unclaimed")?;
    Ok(out)
}

fn slot_of(path: &std::path::Path) -> Result<usize> {
    path.parent()
        .and_then(|parent| parent.to_str())
        .and_then(|parent| parent.strip_prefix("slot-"))
        .and_then(|slot| slot.parse::<usize>().ok())
        .filter(|slot| *slot < SLOTS)
        .ok_or_else(|| invalid("invalid packed extent slot"))
}

/// Greedy containers: complete extents only, under all three caps.
fn containers(extents: &[Extent<'_>]) -> Result<Vec<Range<usize>>> {
    let mut out = Vec::new();
    let mut start = 0;
    while start < extents.len() {
        let mut end = start + 1;
        let mut ranges = extents[start].ranges.len() as u64;
        let mut bytes = extents[start].bytes;
        while end < extents.len()
            && end - start < EXTENTS
            && ranges + extents[end].ranges.len() as u64 <= RANGES
            && bytes + extents[end].bytes <= GROUP_BYTES
        {
            ranges += extents[end].ranges.len() as u64;
            bytes += extents[end].bytes;
            end += 1;
        }
        ensure(
            bytes <= GROUP_BYTES,
            "packed extent exceeds its group size bound",
        )?;
        out.push(start..end);
        start = end;
    }
    Ok(out)
}

/// The 84 byte packed address of one extent, bound to its container.
fn address(
    after: u64,
    through: u64,
    prior: &[usize; SLOTS],
    lengths: &[usize; SLOTS],
) -> Result<Vec<u8>> {
    let mut raw = Vec::with_capacity(WITNESS);
    raw.extend_from_slice(b"QPA1");
    raw.extend_from_slice(&after.to_be_bytes());
    raw.extend_from_slice(&through.to_be_bytes());
    for offset in prior {
        let offset = u32::try_from(*offset)
            .map_err(|_| invalid("packed extent offset exceeds its address"))?;
        raw.extend_from_slice(&offset.to_be_bytes());
    }
    for length in lengths {
        let length = u32::try_from(*length)
            .map_err(|_| invalid("packed slot length exceeds its address"))?;
        raw.extend_from_slice(&length.to_be_bytes());
    }
    ensure(raw.len() == WITNESS, "packed address size changed")?;
    Ok(raw)
}

/// One leaf binds its extent position, packed address and original identity.
fn leaf(extent: &Extent<'_>, address: &[u8]) -> Result<[u8; 32]> {
    let index = u32::try_from(extent.index)
        .map_err(|_| invalid("packed extent ordinal exceeds its leaf"))?;
    let mut hash = Sha256::new();
    hash.update(LEAF);
    hash.update(extent.after.to_be_bytes());
    hash.update(index.to_be_bytes());
    hash.update(Sha256::digest(address));
    hash.update(extent.id);
    Ok(hash.finalize().into())
}

/// Duplicate-last padding over the leaves in original extent order.
fn tree(mut leaves: Vec<[u8; 32]>) -> [u8; 32] {
    while leaves.len() > 1 {
        let mut next = Vec::with_capacity(leaves.len().div_ceil(2));
        for pair in leaves.chunks(2) {
            let mut hash = Sha256::new();
            hash.update(NODE);
            hash.update(pair[0]);
            hash.update(pair.get(1).unwrap_or(&pair[0]));
            next.push(hash.finalize().into());
        }
        leaves = next;
    }
    leaves[0]
}

/// Route bytes of every original extent plus its proof, header excluded.
fn row_bytes(extents: usize) -> Result<u64> {
    let depth = extents.next_power_of_two().ilog2() as u64;
    let proof = PROOF
        .checked_mul(depth)
        .ok_or_else(|| invalid("packed proof overflow"))?;
    let row = ROW
        .checked_add(proof)
        .ok_or_else(|| invalid("packed row overflow"))?;
    (extents as u64)
        .checked_mul(row)
        .ok_or_else(|| invalid("packed route overflow"))
}

/// Write the lane files of one packed slot, omitting empty pieces.
fn emit(
    out: &mut Shape,
    pack: &Pack<'_>,
    slot: usize,
    file: &[u8],
    lanes: usize,
    contiguous: bool,
) -> Result<()> {
    let length = pack.lengths[slot];
    if length == 0 {
        return Ok(());
    }
    ensure(
        file.len() == length,
        "packed slot length differs from its extents",
    )?;
    let mut parts = vec![Vec::new(); lanes];
    if contiguous {
        for (extent, prior) in pack.members.iter().zip(pack.priors) {
            let mut offset = prior[slot];
            for range in &extent.ranges {
                if !range.slots.contains(&slot) {
                    continue;
                }
                let start = offset;
                let mut at = start;
                for (lane, part) in parts.iter_mut().enumerate() {
                    let bytes = strided(start, range.piece, lanes, lane);
                    part.extend_from_slice(&file[at..at + bytes]);
                    at += bytes;
                }
                ensure(
                    at == start + range.piece,
                    "packed range chunks do not cover their piece",
                )?;
                offset = at;
            }
            ensure(
                offset == prior[slot] + extent.lengths[slot],
                "packed extent chunks do not cover their slot",
            )?;
        }
    } else {
        for (lane, part) in parts.iter_mut().enumerate() {
            part.extend(file.iter().skip(lane).step_by(lanes).copied());
        }
    }
    let mut total = 0usize;
    for (lane, bytes) in parts.into_iter().enumerate() {
        if bytes.is_empty() {
            continue;
        }
        total = add(total, bytes.len())?;
        out.slot_bytes[slot][lane] = out.slot_bytes[slot][lane]
            .checked_add(bytes.len() as u64)
            .ok_or_else(|| invalid("packed slot byte overflow"))?;
        let path = PathBuf::from(format!("slot-{slot}/lane-{lane}/{:016x}.qpc", pack.after));
        ensure(
            out.files.insert(path, bytes).is_none(),
            "duplicate packed container file",
        )?;
    }
    ensure(total == length, "packed lanes do not cover their slot")
}
