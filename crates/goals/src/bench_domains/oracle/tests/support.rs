//! Synthetic controls: the existing 4/2 layout, written by hand per group.

use super::super::{Plan, code};
use crate::bench_server::frame_inventory::{Frame, Inventory};
use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

pub(super) fn hex(digest: &[u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(super) fn sha(raw: &[u8]) -> [u8; 32] {
    Sha256::digest(raw).into()
}

pub(super) fn content(seed: u64, length: usize) -> Vec<u8> {
    let mut state = seed.wrapping_mul(0x2545_f491_4f6c_dd1d) | 1;
    (0..length)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect()
}

/// Rows of the existing 4/2 layout, written one file per group.
fn write_control(root: &Path, raw: &[u8]) -> [usize; 4] {
    let digest = sha(raw);
    let even: Vec<u8> = raw.chunks(2).map(|pair| pair[0]).collect();
    let odd: Vec<u8> = raw
        .chunks(2)
        .map(|pair| pair.get(1).copied().unwrap_or(0))
        .collect();
    let xor: Vec<u8> = even.iter().zip(&odd).map(|(a, b)| a ^ b).collect();
    let weighted: Vec<u8> = even
        .iter()
        .zip(&odd)
        .map(|(a, b)| a ^ code::xtime(*b))
        .collect();
    assert_eq!(even.len(), code::piece(raw.len() as u64, 2) as usize);
    let mut slots = [0usize; 4];
    for (role, row) in [even, odd, xor, weighted].iter().enumerate() {
        let group = (usize::from(digest[0]) + role) % 4;
        slots[role] = 2 * group + usize::from((digest[1] >> group) & 1);
        let directory = root.join(format!("slot-{}", slots[role]));
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join(format!("{}.q42", hex(&digest))), row).unwrap();
    }
    slots
}

pub(super) struct Fixture {
    pub(super) root: tempfile::TempDir,
    pub(super) inv: Inventory,
    pub(super) raw: Vec<Vec<u8>>,
}

/// One control range per spec entry: frame sizes and whether the last frame
/// depends on the first. A range body is its frames plus the directory trailer.
pub(super) fn fixture(spec: &[(Vec<usize>, bool)]) -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let mut raw = Vec::new();
    let mut sizes = Vec::new();
    let mut objects = Vec::new();
    let mut frames = Vec::new();
    let mut slots = Vec::new();
    let (mut object_bytes, mut frame_bytes, mut whole_bytes, mut position) = (0, 0, 0, 0u64);
    for (index, (plan, anchored)) in spec.iter().enumerate() {
        let length = plan.iter().sum::<usize>() + 80 + 4 * plan.len();
        let data = content(index as u64 + 1, length);
        let assigned = write_control(root.path(), &data);
        let first = position + 1;
        assert!(!*anchored || plan.len() > 1);
        for (row, size) in plan.iter().enumerate() {
            let anchor = (row + 1 == plan.len() && *anchored).then_some(first);
            frames.push(Frame {
                codec: if anchor.is_some() { 4 } else { 0 },
                decoded: *size as u32,
                digest: [0; 32],
                anchor,
                stored_hash: [0; 32],
            });
            sizes.push((*size as u64, length as u64));
            frame_bytes += *size as u64;
            whole_bytes += length as u64;
            position += 1;
        }
        object_bytes += length as u64;
        objects.push((format!("{}.qpk", hex(&sha(&data))), position));
        slots.push(assigned);
        raw.push(data);
    }
    let inv = Inventory {
        ranges: spec.len() as u64,
        transactions: sizes.len() as u64,
        object_bytes,
        allocated_bytes: 0,
        frame_bytes,
        whole_bytes,
        manifest_sha256: "0".repeat(64),
        sizes,
        objects,
        frames,
        code_mode: None,
        code_slots: slots,
        widths: Vec::new(),
        extent_counts: Vec::new(),
    };
    Fixture { root, inv, raw }
}

pub(super) fn sample() -> Fixture {
    fixture(&[
        (vec![6, 5, 4], true),
        (vec![7], false),
        (vec![3, 9], false),
        (vec![4, 4, 4], true),
        (vec![11], false),
    ])
}

pub(super) fn materialise(plan: &Plan, root: &Path) {
    for slot in 0..plan.links.len() {
        fs::create_dir(root.join(format!("slot-{slot}"))).unwrap();
    }
    for (relative, bytes) in &plan.files {
        fs::write(root.join(relative), bytes).unwrap();
    }
}

pub(super) fn tier(plan: &Plan) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    materialise(plan, root.path());
    root
}

pub(super) fn allocated(root: &Path) -> u64 {
    let mut total = 0;
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        if entry.path().is_dir() {
            for file in fs::read_dir(entry.path()).unwrap() {
                total += file.unwrap().metadata().unwrap().blocks() * 512;
            }
        } else {
            total += entry.metadata().unwrap().blocks() * 512;
        }
    }
    total
}
