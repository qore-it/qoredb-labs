//! Shared fixtures for the indexed generation tests.

use std::fs::{self, File};
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;

use super::super::map::{self, Header, Kind, Node, PAGE, Ref};

use super::super::{Built, Reader};
use crate::Result;
use crate::two_unit::checkpoint::disk::{self, Checkpoint};
use crate::two_unit::checkpoint::image::{BaseRead, Delta, PAGE_BYTES};

pub(super) const LEN: u64 = 10 * PAGE + 777;

/// Deterministic content with every seventh page left as a hole.
pub(super) fn pattern(len: u64, seed: u8) -> Vec<u8> {
    let mut bytes = vec![0; len as usize];
    for (index, page) in bytes.chunks_mut(PAGE_BYTES).enumerate() {
        if index % 7 == 3 {
            continue;
        }
        page.fill((index as u8).wrapping_mul(37).wrapping_add(seed) | 1);
    }
    bytes
}

pub(super) fn page_bytes(source: &[u8], page: u64) -> Box<[u8; PAGE_BYTES]> {
    let mut block = Box::new([0; PAGE_BYTES]);
    let start = (page * PAGE) as usize;
    let end = (start + PAGE_BYTES).min(source.len());
    if start < end {
        block[..end - start].copy_from_slice(&source[start..end]);
    }
    block
}

pub(super) fn delta(len: u64, preserve: u64, changes: Vec<(u64, Box<[u8; PAGE_BYTES]>)>) -> Delta {
    Delta {
        len,
        preserve_pages: preserve,
        changes,
        boundary_read_bytes: 0,
    }
}

pub(super) fn header_bytes(file: &File) -> [u8; PAGE_BYTES] {
    let mut bytes = [0; PAGE_BYTES];
    file.read_exact_at(&mut bytes, 0).unwrap();
    bytes
}

/// Writes a flat generation 0 image exactly as `disk::make_initial` leaves it.
pub(super) fn flat(root: &Path, len: u64, seed: u8) -> Checkpoint {
    let path = disk::checkpoint_path(root, 0);
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .unwrap();
    file.write_all_at(&pattern(len, seed), 0).unwrap();
    Checkpoint {
        generation: 0,
        through: 0,
        anchor: disk::GENESIS,
        len,
        header_sha256: map::hash(&header_bytes(&file)),
    }
}

pub(super) fn read(reader: &Reader, offset: u64, len: usize) -> io::Result<(Vec<u8>, u64)> {
    let mut out = vec![0; len];
    let fetched = reader.read_range_at(offset, &mut out)?;
    Ok((out, fetched))
}

/// Reads every byte through deliberately unaligned chunks.
pub(super) fn read_all(reader: &Reader) -> Vec<u8> {
    let mut out = Vec::new();
    let mut offset = 0;
    while offset < reader.len() {
        let len = 3001usize.min((reader.len() - offset) as usize);
        let (chunk, _) = read(reader, offset, len).unwrap();
        out.extend_from_slice(&chunk);
        offset += len as u64;
    }
    out
}

pub(super) fn open(root: &Path, check: Checkpoint) -> Option<Reader> {
    let mut reads = 0;
    super::super::open(root, check, &mut reads).unwrap()
}

pub(super) fn node_at(file: &File, reference: Ref) -> Node {
    assert_eq!(reference.kind, Kind::Map);
    let mut bytes = [0; PAGE_BYTES];
    file.read_exact_at(&mut bytes, reference.block * PAGE)
        .unwrap();
    assert_eq!(map::hash(&bytes), reference.hash);
    Node::decode(&bytes).unwrap()
}

/// Resolves the data block reference of one page by walking the pack.
pub(super) fn locate(root: &Path, check: Checkpoint, page: u64) -> Ref {
    let file = disk::regular_file(&disk::checkpoint_path(root, check.generation)).unwrap();
    let header = Header::decode(&header_bytes(&file)).unwrap();
    let root_node = node_at(&file, header.root);
    let middle = root_node.entry(map::slot(map::level_one_index(page)));
    let middle_node = node_at(&file, middle);
    let leaf = middle_node.entry(map::slot(map::leaf_index(page)));
    node_at(&file, leaf).entry(map::slot(page))
}

pub(super) fn append(
    root: &Path,
    base: Checkpoint,
    generation: u64,
    delta: &Delta,
) -> Result<Built> {
    super::super::append(
        root,
        base,
        generation,
        generation * 10,
        [generation as u8; 32],
        delta,
    )
}
