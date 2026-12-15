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
}

struct Range {
    through: u64,
    ordinal: u64,
    cumulative: u64,
    sizes: Vec<u64>,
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
    let bytes = &raw[body..raw.len() - 32];
    ensure(
        Sha256::digest(bytes).as_slice() == &tail[48..],
        "directory checksum mismatch",
    )?;
    let mut sizes = Vec::with_capacity(rows);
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
        start = end;
    }
    ensure(body == start, "unaccounted range bytes")?;
    Ok(Range {
        through: number(20),
        ordinal: number(28),
        cumulative: number(36),
        sizes,
        digest: sha256_hex(raw),
        length: raw.len() as u64,
    })
}

pub(crate) fn inspect(dir: &Path, id: StoreId, head: usize) -> Result<Inventory> {
    let mut ranges = Vec::new();
    let mut allocated_bytes = 0;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let meta = entry.path().symlink_metadata()?;
        ensure(
            ranges.len() < head && meta.is_file() && meta.nlink() == 1 && meta.len() <= LIMIT,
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
        ranges.push(range);
    }
    ranges.sort_by_key(|r| r.through);
    let mut sizes = Vec::new();
    let mut frame_bytes = 0;
    let mut object_bytes = 0;
    let mut whole_bytes = 0;
    let mut hashes = Vec::new();
    let mut objects = Vec::new();
    for range in ranges {
        object_bytes += range.length;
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
}
