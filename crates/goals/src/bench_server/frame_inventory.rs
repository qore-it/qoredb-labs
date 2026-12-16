//! Parse public QPR1 offsets independently of the engine and its counters.
pub(crate) mod encoding;
pub(crate) mod extents;
pub(crate) use extents::inspect_extents;
pub(crate) mod placed;
pub(crate) mod window;
use super::{
    matched::{Result, ensure},
    protocol::StoreId,
};
use qoredb_goals::canonical::{digest_of, sha256_hex};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{fs, io::Read, os::unix::fs::MetadataExt, path::Path};

const LIMIT: u64 = 9 * 1024 * 1024;

#[derive(Debug, Eq, PartialEq, Serialize)]
pub(crate) struct Inventory {
    pub ranges: u64,
    pub transactions: u64,
    pub object_bytes: u64,
    pub allocated_bytes: u64,
    pub frame_bytes: u64,
    pub whole_bytes: u64,
    pub manifest_sha256: String,
    #[serde(skip)]
    pub sizes: Vec<(u64, u64)>,
    #[serde(skip)]
    pub objects: Vec<(String, u64)>,
    #[serde(skip)]
    pub frames: Vec<Frame>,
    #[serde(skip)]
    pub code_mode: Option<String>,
    #[serde(skip)]
    pub code_slots: Vec<[usize; 4]>,
    #[serde(skip)]
    pub widths: Vec<u8>,
    #[serde(skip)]
    pub extent_counts: Vec<usize>,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Frame {
    pub codec: u8,
    pub decoded: u32,
    pub digest: [u8; 32],
    pub anchor: Option<u64>,
    pub stored_hash: [u8; 32],
}

struct Range {
    through: u64,
    ordinal: u64,
    cumulative: u64,
    sizes: Vec<u64>,
    frames: Vec<Frame>,
    digest: String,
    length: u64,
}

fn parse(raw: &[u8], store: StoreId) -> Result<Range> {
    ensure(raw.len() >= 84, "truncated range")?;
    let tail = &raw[raw.len() - 80..];
    ensure(
        tail.starts_with(b"QPR1") && tail[4..20] == store.0,
        "unexpected range identity",
    )?;
    let number = |i| u64::from_be_bytes(tail[i..i + 8].try_into().expect("fixed header"));
    let rows = u32::from_be_bytes(tail[44..48].try_into().expect("range width")) as usize;
    ensure(
        (1..=256).contains(&rows) && raw.len() >= 80 + 4 * rows,
        "bad range width",
    )?;
    let body = raw.len() - 80 - 4 * rows;
    let first = number(20)
        .checked_sub(rows as u64 - 1)
        .filter(|n| *n > 0)
        .ok_or_else(|| qoredb_goals::GoalError::Invalid("invalid first range position".into()))?;
    ensure(
        rows == 1 || body <= 64 * 1024,
        "oversized multi-transaction range",
    )?;
    let bytes = &raw[body..raw.len() - 32];
    ensure(
        Sha256::digest(bytes).as_slice() == &tail[48..],
        "directory checksum mismatch",
    )?;
    let mut sizes = Vec::with_capacity(rows);
    let mut frames: Vec<Frame> = Vec::with_capacity(rows);
    let mut remaining = 8 * 1024 * 1024;
    let mut start = 0;
    for offset in bytes[..rows * 4].as_chunks::<4>().0 {
        let end = u32::from_be_bytes(*offset) as usize;
        ensure(end <= body && end >= start + 42, "invalid frame length")?;
        let frame = &raw[start..end];
        ensure(
            frame.starts_with(b"QTF1")
                && Sha256::digest(&frame[..frame.len() - 32]).as_slice()
                    == &frame[frame.len() - 32..],
            "invalid stored transaction",
        )?;
        sizes.push(frame.len() as u64);
        let decoded = u32::from_be_bytes(frame[5..9].try_into().expect("frame header"));
        let codec = frame[4];
        let length = frame.len() - 41;
        ensure(
            (1..=remaining).contains(&decoded)
                && match codec {
                    0 => length == decoded as usize,
                    1..=4 => length < decoded as usize,
                    _ => false,
                },
            "invalid transaction representation",
        )?;
        remaining -= decoded;
        let anchor = if codec == 4 {
            ensure(
                length > 40 && decoded <= 32768,
                "truncated or oversized temporal frame",
            )?;
            let seq = u64::from_be_bytes(frame[9..17].try_into().expect("anchor sequence"));
            let i = seq
                .checked_sub(first)
                .and_then(|i| usize::try_from(i).ok())
                .filter(|&i| i < frames.len())
                .ok_or_else(|| {
                    qoredb_goals::GoalError::Invalid(
                        "reference outside range or not earlier".into(),
                    )
                })?;
            ensure(
                frames[i].anchor.is_none()
                    && frames[i].decoded <= 32768
                    && frames[i].decoded <= 2 * decoded
                    && frames[i].stored_hash == frame[17..49],
                "wrong anchor digest, chain or charge",
            )?;
            Some(seq)
        } else {
            None
        };
        if codec >= 3 {
            let offset = if codec == 4 { 49 } else { 9 };
            ensure(
                frame[offset..frame.len() - 32].starts_with(&[0x28, 0xb5, 0x2f, 0xfd]),
                "invalid packed stream",
            )?;
        }
        frames.push(Frame {
            codec,
            decoded,
            anchor,
            stored_hash: Sha256::digest(frame).into(),
            digest: frame[frame.len() - 32..].try_into().expect("digest"),
        });
        start = end;
    }
    ensure(body == start, "unaccounted range bytes")?;
    Ok(Range {
        through: number(20),
        ordinal: number(28),
        cumulative: number(36),
        sizes,
        frames,
        digest: sha256_hex(raw),
        length: raw.len() as u64,
    })
}

pub(crate) fn inspect(dir: &Path, id: StoreId, head: usize) -> Result<Inventory> {
    collect(&[dir.to_path_buf()], id, head)
}

pub(crate) fn inspect_pool(dir: &Path, id: StoreId, head: usize) -> Result<Inventory> {
    let dirs: Vec<_> = (0..8).map(|n| dir.join(format!("slot-{n}"))).collect();
    collect(&dirs, id, head)
}

fn collect(dirs: &[std::path::PathBuf], id: StoreId, head: usize) -> Result<Inventory> {
    let mut ranges = Vec::new();
    let mut allocated_bytes = 0;
    let mut seen = std::collections::BTreeSet::new();
    for dir in dirs {
        ensure(
            dir.symlink_metadata()?.is_dir(),
            "inventory requires real slot directories",
        )?;
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let meta = entry.path().symlink_metadata()?;
            ensure(
                meta.is_file() && meta.nlink() == 1 && meta.len() <= LIMIT,
                "unexpected object in frame benchmark",
            )?;
            let mut data = Vec::new();
            fs::File::open(entry.path())?
                .take(LIMIT + 1)
                .read_to_end(&mut data)?;
            let range = parse(&data, id)?;
            ensure(
                data.len() as u64 == meta.len()
                    && entry.file_name().to_str() == Some(&format!("{}.qpk", range.digest)),
                "tier file name or length mismatch",
            )?;
            allocated_bytes += meta.blocks() * 512;
            if seen.insert(range.digest.clone()) {
                ensure(ranges.len() < head, "more objects than positions")?;
                ranges.push(range);
            }
        }
    }
    assemble(ranges, allocated_bytes, head)
}

fn assemble(mut ranges: Vec<Range>, allocated_bytes: u64, head: usize) -> Result<Inventory> {
    ranges.sort_by_key(|r| r.through);
    let mut sizes = Vec::new();
    let mut frame_bytes = 0;
    let mut object_bytes = 0;
    let mut whole_bytes = 0;
    let mut hashes = Vec::new();
    let mut objects = Vec::new();
    let mut frames = Vec::new();
    for range in ranges {
        object_bytes += range.length;
        frames.extend(range.frames);
        for size in range.sizes {
            frame_bytes += size;
            whole_bytes += range.length;
            sizes.push((size, range.length));
        }
        objects.push((format!("{}.qpk", range.digest), range.through));
        hashes.push(range.digest);
        ensure(
            range.through == sizes.len() as u64
                && sizes.len() <= head
                && range.ordinal == hashes.len() as u64
                && range.cumulative == frame_bytes,
            "tier range inventory is not consecutive",
        )?;
    }
    ensure(!sizes.is_empty(), "no externally routed history")?;
    Ok(Inventory {
        ranges: hashes.len() as u64,
        transactions: sizes.len() as u64,
        object_bytes,
        allocated_bytes,
        frame_bytes,
        whole_bytes,
        manifest_sha256: digest_of(&hashes)?,
        sizes,
        objects,
        frames,
        code_mode: None,
        code_slots: Vec::new(),
        widths: Vec::new(),
        extent_counts: Vec::new(),
    })
}

pub(crate) fn inspect_code(root: &Path, id: StoreId, head: usize) -> Result<Inventory> {
    inspect_placed(root, id, head, "digest")
}

pub(crate) fn inspect_placed(
    root: &Path,
    id: StoreId,
    head: usize,
    mode: &str,
) -> Result<Inventory> {
    inspect_window(root, id, head, mode, &[])
}

pub(crate) fn inspect_window(
    root: &Path,
    id: StoreId,
    head: usize,
    mode: &str,
    widths: &[u8],
) -> Result<Inventory> {
    use crate::check_store::tier_code;
    use qoredb_goals::GoalError;
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    let mut pieces = BTreeMap::<String, [Option<(PathBuf, usize)>; 4]>::new();
    let mut allocated = 0;
    for index in 0..8 {
        let path = root.join(format!("slot-{index}"));
        ensure(path.symlink_metadata()?.is_dir(), "invalid coded directory")?;
        for file in fs::read_dir(path)? {
            let file = file?;
            let meta = file.path().symlink_metadata()?;
            let bad = || GoalError::Invalid("unsafe or misplaced coded shard".into());
            ensure(
                meta.is_file() && meta.nlink() == 1 && (1..=LIMIT / 2).contains(&meta.len()),
                "invalid coded file",
            )?;
            let key = file.file_name();
            let hash = key
                .to_str()
                .and_then(|s| s.strip_suffix(".q42"))
                .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or_else(bad)?;
            let mut digest = [0u8; 32];
            for (b, pair) in digest.iter_mut().zip(hash.as_bytes().as_chunks::<2>().0) {
                *b = u8::from_str_radix(std::str::from_utf8(pair).expect("ascii"), 16)
                    .map_err(|_| bad())?;
            }
            let role = (0..4)
                .find(|&r| tier_code::role_slot(&digest, r) / 2 == index / 2)
                .ok_or_else(bad)?;
            let entry = pieces.entry(hash.to_owned()).or_default();
            ensure(
                entry[role as usize]
                    .replace((file.path(), usize::from(index)))
                    .is_none()
                    && pieces.len() <= head,
                "duplicate or excessive coded objects",
            )?;
            allocated += meta.blocks() * 512;
        }
    }
    let mut ranges = Vec::new();
    let mut actual = BTreeMap::new();
    for (hash, files) in pieces {
        let mut shards = [const { Vec::new() }; 4];
        let mut assigned = [0usize; 4];
        for (i, (file, bytes)) in files.into_iter().zip(&mut shards).enumerate() {
            let (path, slot) =
                file.ok_or_else(|| GoalError::Invalid("missing coded shard".into()))?;
            assigned[i] = slot;
            fs::File::open(path)?
                .take(LIMIT / 2 + 1)
                .read_to_end(bytes)?;
        }
        ensure(
            shards[0].len() == shards[1].len(),
            "uneven systematic shards",
        )?;
        let mut raw: Vec<u8> = shards[0]
            .iter()
            .zip(&shards[1])
            .flat_map(|(&a, &b)| [a, b])
            .collect();
        if sha256_hex(&raw) != hash {
            ensure(raw.pop() == Some(0), "noncanonical coding pad")?;
        }
        let range = parse(&raw, id)?;
        ensure(
            range.digest == hash && tier_code::encode(&raw) == shards,
            "coded range or parity mismatch",
        )?;
        actual.insert(range.through, assigned);
        ranges.push(range);
    }
    let mut inventory = assemble(ranges, allocated, head)?;
    inventory.code_mode = Some(mode.to_owned());
    let plan = if matches!(mode, "online" | "window") {
        let lengths: Vec<_> = inventory
            .objects
            .iter()
            .map(|(_, end)| inventory.sizes[*end as usize - 1].1)
            .collect();
        inventory.widths = widths.to_vec();
        Some(window::replay(mode, &lengths, widths)?)
    } else {
        ensure(
            widths.is_empty(),
            "unexpected horizon on original placement",
        )?;
        None
    };
    let mut layout = placed::Loads::default();
    for (i, (name, end)) in inventory.objects.iter().enumerate() {
        let bytes = inventory.sizes[*end as usize - 1].1;
        let roles = if let Some(p) = &plan {
            window::roles(name, p.masks[i])?
        } else {
            layout.place(mode, name, bytes)?
        };
        inventory.code_slots.push(roles);
        ensure(
            actual.get(end) == Some(&roles),
            "coded object occupies the wrong slot",
        )?;
    }
    Ok(inventory)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut data = b"QTF1\x00\x00\x00\x00\x01x".to_vec();
        data.extend_from_slice(&Sha256::digest(&data));
        let offset = data.len();
        data.extend_from_slice(&(offset as u32).to_be_bytes());
        data.extend_from_slice(b"QPR1");
        data.extend_from_slice(&[5; 16]);
        for v in [1u64, 1, offset as u64] {
            data.extend_from_slice(&v.to_be_bytes());
        }
        data.extend_from_slice(&1u32.to_be_bytes());
        data.extend_from_slice(&Sha256::digest(&data[offset..]));
        data
    }

    #[test]
    fn checks_each_frame_and_its_directory_not_just_the_filename() {
        let bytes = sample();
        let id = StoreId([5; 16]);
        let r = parse(&bytes, id).unwrap();
        assert_eq!(r.sizes, [42]);
        assert_eq!(r.length, 126);
        for i in 0..bytes.len() {
            let mut damaged = bytes.clone();
            damaged[i] ^= 1;
            assert!(parse(&damaged, id).is_err(), "byte {i}");
        }
        assert!(parse(&bytes, StoreId([4; 16])).is_err());
    }

    #[test]
    fn verified_objects_require_all_four_correctly_placed_shards() {
        use crate::check_store::tier_code::{encode, role_slot};
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        for i in 0..8 {
            fs::create_dir(dir.join(format!("slot-{i}"))).unwrap();
        }
        let id = StoreId([5; 16]);
        let raw = sample();
        let digest: [u8; 32] = Sha256::digest(&raw).into();
        let path = |i| {
            dir.join(format!("slot-{i}"))
                .join(format!("{}.q42", sha256_hex(&raw)))
        };
        let shards = encode(&raw);
        for (role, data) in shards.iter().enumerate() {
            let file = path(role_slot(&digest, role as u8));
            fs::write(file, data).unwrap();
        }
        let inventory = inspect_code(dir, id, 1).unwrap();
        assert_eq!(inventory.object_bytes, raw.len() as u64);
        for (role, data) in shards.iter().enumerate() {
            let slot = role_slot(&digest, role as u8);
            let file = path(slot);
            fs::rename(&file, path(slot ^ 1)).unwrap();
            assert!(inspect_code(dir, id, 1).is_err());
            fs::remove_file(path(slot ^ 1)).unwrap();
            assert!(inspect_code(dir, id, 1).is_err());
            let mut bad = data.clone();
            bad[3] ^= 1;
            fs::write(&file, bad).unwrap();
            assert!(inspect_code(dir, id, 1).is_err());
            fs::write(&file, data).unwrap();
        }
    }

    #[test]
    fn rechecksummed_unknown_codec_or_invalid_work_never_counts() {
        for (codec, len) in [(3, 2u32), (0, 2), (1, 1), (2, 1), (2, 8 * 1024 * 1024 + 1)] {
            let mut data = sample();
            data[4] = codec;
            data[5..9].copy_from_slice(&len.to_be_bytes());
            let digest = Sha256::digest(&data[..10]);
            data[10..42].copy_from_slice(&digest);
            assert!(parse(&data, StoreId([5; 16])).is_err());
        }
    }
}
