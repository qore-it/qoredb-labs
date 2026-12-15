//! Parse public QPR1 offsets independently of the engine and its counters.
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
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Frame {
    pub codec: u8,
    pub decoded: u32,
    pub digest: [u8; 32],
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
    let mut frames = Vec::with_capacity(rows);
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
                    1 | 2 => length < decoded as usize,
                    _ => false,
                },
            "invalid transaction representation",
        )?;
        remaining -= decoded;
        frames.push(Frame {
            codec,
            decoded,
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
    })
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
