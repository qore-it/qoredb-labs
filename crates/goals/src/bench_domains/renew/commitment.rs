//! Rebuild one enrollment generation from the verified media, without the engine.
mod records;
use crate::bench_server::frame_inventory::Inventory;
use qoredb_goals::GoalError;
use records::commitments;
#[cfg(test)]
use records::media;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

#[cfg(test)]
mod tests;

/// `QDI1`, the width, the nonce, the marker and the census: everything the seed covers.
const HEADER: usize = 109;
/// The seed's header plus its tree root.
const SEALED: usize = HEADER + 32;
const RANGES_MAX: usize = 4096;
const COUNT_MAX: usize = 256;
const WIDTH_MAX: u64 = 256;
const EXTENT_BYTES: u64 = 8 * 1024 * 1024;
const HORIZON_MAX: u8 = 9;
const WIDE: usize = 12;
/// One range's fixed directory: tag, identity and checksum.
const DIRECTORY: u64 = 80;
const ROUTE: &[u8] = b"QoreDB/route/v1";
const WITNESS: &[u8] = b"QoreDB/witness/v1";
const LEAF: &[u8] = b"QoreDB/leaf/v1";
const NODE: &[u8] = b"QoreDB/node/v1";
const SPAN: &[u8] = b"QoreDB/extent/v1";

type Res<T> = std::result::Result<T, GoalError>;
type Pair = (Vec<u8>, Vec<u8>);

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("domain commitment: {why}"))
}

fn ensure(ok: bool, why: &str) -> Res<()> {
    if ok {
        return Ok(());
    }
    Err(invalid(why))
}

fn add(at: u64, step: u64, why: &str) -> Res<u64> {
    at.checked_add(step).ok_or_else(|| invalid(why))
}

fn sized(value: u64, why: &str) -> Res<u32> {
    u32::try_from(value).map_err(|_| invalid(why))
}

fn tag(parts: &[&[u8]]) -> [u8; 32] {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(part);
    }
    hash.finalize().into()
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(2 * bytes.len());
    for byte in bytes {
        write!(text, "{byte:02x}").expect("hex string");
    }
    text
}

fn occupied(sizes: &[u64]) -> u64 {
    sizes.iter().filter(|size| **size > 0).count() as u64
}

/// One required group's bytes for one range: `ceil(length / (groups - 2))`.
fn piece(len: u64, groups: usize) -> Res<u64> {
    ensure((4..=6).contains(&groups), "code width must be 4, 5 or 6")?;
    let step = len.div_ceil(groups as u64 - 2);
    ensure(
        len > 0 && step <= EXTENT_BYTES,
        "range exceeds its file bound",
    )?;
    Ok(step)
}

/// The group slot bits one range commits to, one bit per group.
fn mask(slots: &[usize], groups: usize) -> Res<u8> {
    let (mut seen, mut bits) = (0u8, 0u8);
    for &slot in slots {
        ensure(slot < 2 * groups, "slot outside its width")?;
        let group = slot / 2;
        ensure(seen & (1 << group) == 0, "two roles in one group")?;
        seen |= 1 << group;
        bits |= ((slot & 1) as u8) << group;
    }
    ensure(
        seen == (1u16 << groups).saturating_sub(1) as u8,
        "unclaimed group",
    )?;
    Ok(bits)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Balanced,
    Online,
    Window,
}

impl Mode {
    fn parse(mode: Option<&str>) -> Res<Self> {
        match mode {
            Some("balanced") => Ok(Self::Balanced),
            Some("online") => Ok(Self::Online),
            Some("window") => Ok(Self::Window),
            _ => Err(invalid("unknown coded placement policy")),
        }
    }

    /// The placement tag, its locator tag and the horizon this policy may see.
    fn wire(self) -> (&'static [u8; 4], &'static [u8; 4], u8) {
        match self {
            Self::Balanced => (b"QBB1", b"QXB1", 0),
            Self::Online => (b"QBO1", b"QXO1", 1),
            Self::Window => (b"QBW1", b"QXW1", HORIZON_MAX),
        }
    }
}

/// The authenticated source prefix: one sealed range per external position.
struct Source {
    id: [u8; 16],
    keys: Vec<u64>,
    lengths: Vec<u64>,
    digests: Vec<[u8; 32]>,
    rows: Vec<Vec<(u32, [u8; 32])>>,
    slots: Vec<[usize; 4]>,
    mode: Mode,
    widths: Vec<u8>,
    counts: Vec<usize>,
    width: usize,
    frame_bytes: u64,
    bytes: u64,
}

impl Source {
    fn reconstruct(
        id: [u8; 16],
        inv: &Inventory,
        objects: &[([u8; 32], u64)],
        counts: &[usize],
        width: u64,
    ) -> Res<Self> {
        let ranges = inv.objects.len();
        ensure(
            inv.frames.len() == inv.sizes.len() && inv.transactions == inv.sizes.len() as u64,
            "short frames",
        )?;
        ensure(
            inv.ranges >= 1 && inv.ranges as usize == ranges && inv.ranges as usize <= RANGES_MAX,
            "short ranges",
        )?;
        ensure(
            inv.code_slots.len() == ranges && objects.len() == ranges && !inv.sizes.is_empty(),
            "short slots",
        )?;
        let (mut keys, mut lengths) = (Vec::new(), Vec::new());
        let (mut digests, mut rows) = (Vec::new(), Vec::new());
        let mut total = 0u64;
        let mut at = 0usize;
        for (name, through) in &inv.objects {
            let end = usize::try_from(*through).map_err(|_| invalid("unbounded range"))?;
            ensure(
                end > at && end <= inv.sizes.len(),
                "range is not consecutive",
            )?;
            let mut cursor = 0u64;
            let mut steps = Vec::with_capacity(end - at);
            for (offset, (size, _)) in inv.sizes[at..end].iter().enumerate() {
                cursor = add(cursor, *size, "proof byte overflow")?;
                steps.push((
                    sized(cursor, "long proof span")?,
                    inv.frames[at + offset].stored_hash,
                ));
            }
            let length = inv.sizes[end - 1].1;
            ensure(
                cursor + DIRECTORY + 4 * steps.len() as u64 == length,
                "range layout changed",
            )?;
            total = add(total, length, "range byte overflow")?;
            keys.push(*through);
            lengths.push(length);
            digests.push(super::super::oracle::hex_digest(name)?);
            rows.push(steps);
            at = end;
        }
        ensure(at == inv.sizes.len(), "unclaimed control positions")?;
        let directory = DIRECTORY * inv.ranges + 4 * inv.transactions;
        ensure(total == inv.frame_bytes + directory, "range census changed")?;
        ensure(
            objects.iter().zip(&lengths).all(|(o, &len)| o.1 == len),
            "range length changed",
        )?;
        ensure(
            objects.iter().map(|o| o.0).eq(digests.iter().copied()),
            "range identity changed",
        )?;
        ensure(
            !counts.is_empty() && counts.iter().sum::<usize>() == lengths.len(),
            "short counts",
        )?;
        ensure(
            counts.iter().all(|count| (1..=COUNT_MAX).contains(count)),
            "invalid count",
        )?;
        ensure(
            (2..=WIDTH_MAX).contains(&width),
            "extent width out of bounds",
        )?;
        let width = width as usize;
        ensure(
            counts.iter().all(|count| *count <= width),
            "count exceeds its width",
        )?;
        let mode = Mode::parse(inv.code_mode.as_deref())?;
        let balanced = mode.wire().2 == 0;
        ensure(!balanced || inv.widths.is_empty(), "unexpected horizon")?;
        ensure(
            balanced || inv.widths.len() == lengths.len(),
            "short horizon",
        )?;
        Ok(Self {
            id,
            keys,
            lengths,
            digests,
            rows,
            slots: inv.code_slots.clone(),
            mode,
            widths: inv.widths.clone(),
            counts: counts.to_vec(),
            width,
            frame_bytes: inv.frame_bytes,
            bytes: total,
        })
    }
}

/// The source prefix's own coded media, rebuilt from the counts and the control slots.
struct Layout {
    files: Vec<[u64; 8]>,
    ids: Vec<[u8; 32]>,
    loads: [u64; 16],
    odd: u64,
}

fn layout(s: &Source) -> Res<Layout> {
    let (mut files, mut ids, mut loads, mut odd) = (Vec::new(), Vec::new(), [0u64; 16], 0u64);
    let mut first = 0usize;
    for &count in &s.counts {
        let (mut sizes, mut total) = ([0u64; 8], 0u64);
        let mut extent = Sha256::new();
        extent.update(SPAN);
        for i in first..first + count {
            let (bits, step) = (mask(&s.slots[i], 4)?, piece(s.lengths[i], 4)?);
            total = add(total, s.lengths[i], "extent byte overflow")?;
            ensure(
                count == 1 || total <= EXTENT_BYTES,
                "extent exceeds its size bound",
            )?;
            extent.update(s.digests[i]);
            for &slot in &s.slots[i] {
                sizes[slot] = add(sizes[slot], step, "slot file overflow")?;
                extent.update([slot as u8]);
            }
            if s.mode == Mode::Balanced {
                let row = (0..8).min_by_key(|&row| (loads[row], row)).unwrap_or(0);
                let derived = (row as u8 & 7) | (((row as u8).count_ones() as u8 & 1) << 3);
                ensure(derived == bits, "balanced bucket differs from its mask")?;
                loads[row] = add(loads[row], step, "load overflow")?;
            } else {
                let width = *s.widths.get(i).ok_or_else(|| invalid("missing horizon"))?;
                ensure(
                    width >= 1 && width <= s.mode.wire().2,
                    "horizon exceeds its limit",
                )?;
                ensure(
                    usize::from(width) <= s.lengths.len() - i,
                    "horizon past the tail",
                )?;
                loads[usize::from(bits)] = add(loads[usize::from(bits)], step, "load overflow")?;
            }
            odd = add(odd, s.lengths[i] % 2, "padding overflow")?;
        }
        ids.push(extent.finalize().into());
        files.push(sizes);
        first += count;
    }
    ensure(first == s.lengths.len(), "unclaimed control ranges")?;
    let count = if s.mode.wire().2 == 0 { 8 } else { 16 };
    let media = loads[..count]
        .iter()
        .try_fold(0u64, |at, &v| add(at, v, "load overflow"))?;
    ensure(
        media * 2 == add(s.bytes, odd, "body overflow")?,
        "bucket totals changed",
    )?;
    Ok(Layout {
        files,
        ids,
        loads,
        odd,
    })
}

/// `QBE1` over the placement row over `QPZ1` over `QPX2` over three `QPR1` prefixes.
fn marker(s: &Source, l: &Layout) -> Res<Vec<u8>> {
    let through = *s.keys.last().ok_or_else(|| invalid("empty prefix"))?;
    let partitions = s.lengths.len() as u64;
    ensure(
        partitions > 0 && partitions <= through,
        "invalid partition counts",
    )?;
    ensure(
        through.div_ceil(COUNT_MAX as u64) <= partitions,
        "invalid partition width",
    )?;
    ensure(s.frame_bytes >= through, "prefix shorter than its keys")?;
    let mut prefix = b"QPR1".to_vec();
    prefix.extend_from_slice(&s.id);
    for word in [through, partitions, s.frame_bytes] {
        prefix.extend_from_slice(&word.to_be_bytes());
    }
    prefix.extend_from_slice(&Sha256::digest(&prefix));
    let mut packed = b"QPZ1".to_vec();
    packed.extend_from_slice(b"QPX2");
    for _ in 0..3 {
        packed.extend_from_slice(&prefix);
    }
    packed.extend_from_slice(&Sha256::digest(&packed));
    ensure(
        prefix.len() == 76 && packed.len() == 268,
        "route width changed",
    )?;
    let count = if s.mode.wire().2 == 0 { 8 } else { 16 };
    let mut placement = s.mode.wire().0.to_vec();
    placement.extend_from_slice(&l.odd.to_be_bytes());
    for value in &l.loads[..count] {
        placement.extend_from_slice(&value.to_be_bytes());
    }
    placement.extend_from_slice(&packed);
    placement.extend_from_slice(&Sha256::digest(&placement));
    let files: u64 = l.files.iter().map(|sizes| occupied(sizes)).sum();
    let mut census = b"QBE1".to_vec();
    census.extend_from_slice(&(s.width as u32).to_be_bytes());
    for word in [l.ids.len() as u64, files, add(s.bytes, l.odd, "coded")? * 2] {
        census.extend_from_slice(&word.to_be_bytes());
    }
    census.extend_from_slice(&placement);
    census.extend_from_slice(&Sha256::digest(&census));
    Ok(census)
}

/// The arm as it was enrolled: its width, its trusted slots and its exact slot files.
struct Plan<'a> {
    groups: usize,
    roles: &'a [Vec<usize>],
    files: &'a BTreeMap<PathBuf, Vec<u8>>,
    units: &'a BTreeMap<PathBuf, usize>,
    group_bytes: u64,
}

fn leaves(units: &[Pair], s: &Source) -> Res<Vec<[u8; 32]>> {
    ensure(units.len() == s.counts.len(), "incomplete domain units")?;
    let (mut out, mut first, mut after) = (Vec::new(), 0usize, 0u64);
    for (index, (route, witness)) in units.iter().enumerate() {
        let mut hash = Sha256::new();
        hash.update(LEAF);
        hash.update(after.to_be_bytes());
        hash.update((index as u32).to_be_bytes());
        hash.update(Sha256::digest(route));
        hash.update(Sha256::digest(witness));
        out.push(hash.finalize().into());
        first += s.counts[index];
        after = s.keys[first - 1];
    }
    Ok(out)
}

/// `QoreDB/node/v1`, duplicating the last leaf of an odd level.
fn tree(mut leaves: Vec<[u8; 32]>) -> Res<[u8; 32]> {
    ensure(
        !leaves.is_empty() && leaves.len() <= RANGES_MAX,
        "invalid tree size",
    )?;
    while leaves.len() > 1 {
        leaves = leaves
            .chunks(2)
            .map(|pair| tag(&[NODE, &pair[0], pair.get(1).unwrap_or(&pair[0])]))
            .collect();
    }
    Ok(leaves[0])
}

fn derive(s: &Source, p: &Plan<'_>, nonce: [u8; 16], fingerprint: [u8; 32]) -> Res<String> {
    let l = layout(s)?;
    let group = s
        .lengths
        .iter()
        .try_fold(0u64, |at, &len| add(at, piece(len, p.groups)?, "group"))?;
    ensure(group == p.group_bytes, "group bytes differ")?;
    let records = s
        .rows
        .iter()
        .try_fold(0u64, |at, r| add(at, 192 + 36 * r.len() as u64, "row"))?;
    let mut header = b"QDI1".to_vec();
    header.push(p.groups as u8);
    header.extend_from_slice(&nonce);
    header.extend_from_slice(&Sha256::digest(marker(s, &l)?));
    for word in [records, group, p.files.len() as u64] {
        header.extend_from_slice(&word.to_be_bytes());
    }
    header.extend_from_slice(&fingerprint);
    ensure(header.len() == HEADER, "unexpected header size")?;
    let seed: [u8; 32] = Sha256::digest(&header).into();
    header.extend_from_slice(&tree(leaves(&commitments(s, p, &l, &seed)?, s)?)?);
    ensure(header.len() == SEALED, "unexpected root size")?;
    Ok(hex(&Sha256::digest(&header)))
}

/// The parent's check compares this against the generation the engine published.
pub(super) fn generation(
    arm: &super::super::Arm<'_>,
    nonce: [u8; 16],
) -> Result<String, qoredb_goals::GoalError> {
    let (subject, plan) = (&arm.run.subject, &arm.plan);
    let objects: Vec<_> = plan.objects.iter().map(|o| (o.digest, o.length)).collect();
    let extent = &subject.report["extent"];
    let width = extent["width"]
        .as_u64()
        .ok_or_else(|| invalid("missing extent width"))?;
    let s = Source::reconstruct(
        subject.id.0,
        &subject.inventory,
        &objects,
        &plan.counts,
        width,
    )?;
    let p = Plan {
        groups: arm.groups,
        roles: &plan.roles,
        files: &plan.files,
        units: &plan.file_units,
        group_bytes: plan.group_bytes,
    };
    derive(&s, &p, nonce, super::super::seal::expected(subject, plan)?)
}
