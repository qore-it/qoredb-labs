//! Outer guards, coded stripe installation and counted physical reads.

use crate::codes;
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::edge;
use qoredb_goals::edge_space::{GUARD, WINDOW};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

pub use crate::records::{Manifest, fixture, report};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub const RECORDS: usize = 25;
pub const RECORD_BYTES: usize = 4608;
pub const BUNDLE_INNER: usize = 4544;
pub const BACKGROUND_LABEL: &[u8] = b"qoredb-edge-023/background/v1";
pub const RECORD_SOURCE: &str = "physical/One-4608/bundle.bin";
pub const DIRECTORY_SOURCE: &str = "physical/One-4608/directory.bin";
pub const CATALOG_SOURCE: &str = "physical/One-4608/catalog.bin";

#[derive(Clone, Copy)]
pub struct Shape {
    pub name: &'static str,
    pub inner: usize,
    pub origins: usize,
    pub source: &'static str,
}

pub const BUNDLE: Shape = Shape {
    name: "bundle",
    inner: BUNDLE_INNER,
    origins: RECORDS,
    source: RECORD_SOURCE,
};

pub const DIRECTORY: Shape = Shape {
    name: "directory",
    inner: WINDOW,
    origins: 1,
    source: DIRECTORY_SOURCE,
};

impl Shape {
    pub fn physical(&self) -> usize {
        self.inner + GUARD
    }
}

pub struct Stripe {
    pub shape: Shape,
    pub payload: Vec<Vec<Vec<u8>>>,
    pub background_sha256: String,
}

impl Stripe {
    pub fn symbol(&self, node: usize, row: usize) -> &[u8] {
        &self.payload[node][row]
    }
}

pub fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(out, "{byte:02x}").expect("writing to String cannot fail");
    }
    out
}

fn stream(label: &[u8], slot: usize, width: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(width + 32);
    let mut counter = 0u64;
    while out.len() < width {
        let mut hasher = Sha256::new();
        hasher.update(label);
        hasher.update((slot as u64).to_le_bytes());
        hasher.update(counter.to_le_bytes());
        out.extend_from_slice(&hasher.finalize());
        counter += 1;
    }
    out.truncate(width);
    out
}

/// Distinct deterministic background for every unused data coordinate.
pub fn background(shape: Shape, slot: usize) -> Vec<u8> {
    assert!(slot >= shape.origins);
    let mut label = Vec::new();
    label.extend_from_slice(BACKGROUND_LABEL);
    label.extend_from_slice(shape.name.as_bytes());
    stream(&label, slot, shape.inner)
}

pub fn build(shape: Shape, origins: &[Vec<u8>]) -> Result<Stripe> {
    if origins.len() != shape.origins {
        return Err(format!("{} needs {} origins", shape.name, shape.origins).into());
    }
    if origins.iter().any(|slot| slot.len() != shape.inner) {
        return Err(format!("{} origin width differs", shape.name).into());
    }
    let mut slots = Vec::with_capacity(codes::SLOTS);
    for slot in 0..codes::SLOTS {
        if slot < origins.len() {
            slots.push(origins[slot].clone());
        } else {
            slots.push(background(shape, slot));
        }
    }
    let mut seen = BTreeSet::new();
    for payload in &slots {
        if !seen.insert(sha256_hex(payload)) {
            return Err(format!("{} has a repeated data slot", shape.name).into());
        }
    }
    let mut hasher = Sha256::new();
    for payload in slots.iter().skip(shape.origins) {
        hasher.update(payload);
    }
    let background_sha256 = hex(hasher.finalize().as_slice());
    Ok(Stripe {
        shape,
        payload: codes::encode(&slots, shape.inner),
        background_sha256,
    })
}

pub fn zone(root: &Path, shape: Shape, node: usize) -> PathBuf {
    root.join(shape.name).join(format!("zone-{node}"))
}

pub fn symbol_path(root: &Path, shape: Shape, node: usize, row: usize) -> PathBuf {
    zone(root, shape, node).join(format!("symbol-{row}"))
}

pub fn position(_shape: Shape, node: usize, row: usize) -> usize {
    node * codes::ROWS + row
}

pub fn record(shape: Shape, node: usize, row: usize, payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(shape.physical());
    bytes.extend_from_slice(&edge::guard(position(shape, node, row), payload));
    bytes.extend_from_slice(payload);
    bytes
}

pub fn fresh(path: &Path) -> Result<()> {
    fs::create_dir(path)
        .map_err(|error| format!("refusing to reuse {}: {error}", path.display()))?;
    Ok(())
}

pub fn put(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

pub fn sync_dir(path: &Path) -> Result<()> {
    File::open(path)?.sync_all()?;
    Ok(())
}

pub fn write(root: &Path, stripes: &[Stripe; 2], manifest: &Manifest) -> Result<()> {
    for stripe in stripes {
        for node in 0..codes::NODES {
            let dir = zone(root, stripe.shape, node);
            fs::create_dir_all(&dir)?;
            for row in 0..codes::ROWS {
                put(
                    &dir.join(format!("symbol-{row}")),
                    &record(stripe.shape, node, row, stripe.symbol(node, row)),
                )?;
            }
            sync_dir(&dir)?;
        }
    }
    let bytes = serde_json::to_vec(manifest)?;
    put(&root.join("manifest.json"), &bytes)?;
    sync_dir(root)
}

/// Physical read: the 64 B outer guard and the inner payload are both charged.
pub fn read_symbol(root: &Path, shape: Shape, node: usize, row: usize) -> Result<Vec<u8>> {
    let bytes = fs::read(symbol_path(root, shape, node, row))?;
    let inner = edge::strip(position(shape, node, row), &bytes)?;
    if inner.len() != shape.inner {
        return Err(format!("{}/{node}/{row} inner width differs", shape.name).into());
    }
    Ok(inner.to_vec())
}

#[derive(Clone, Default)]
pub struct ReadLog {
    pub packets: usize,
    pub bytes: u64,
    pub rows: Vec<Vec<usize>>,
}

impl ReadLog {
    pub fn new() -> ReadLog {
        ReadLog {
            packets: 0,
            bytes: 0,
            rows: vec![Vec::new(); codes::NODES],
        }
    }

    pub fn record(&mut self, node: usize, row: usize, physical: usize) {
        self.packets += 1;
        self.bytes += physical as u64;
        self.rows[node].push(row);
    }

    pub fn run_counts(&self) -> [usize; codes::NODES] {
        std::array::from_fn(|node| runs(&self.rows[node]))
    }
}

pub fn runs(rows: &[usize]) -> usize {
    let mut sorted = rows.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut count = 0usize;
    for (index, row) in sorted.iter().enumerate() {
        if index == 0 || *row != sorted[index - 1] + 1 {
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outer_guard_round_trips_with_the_library_format() {
        let payload = vec![7u8; 4544];
        let record = crate::store::record(BUNDLE, 3, 4, &payload);
        assert_eq!(record.len(), RECORD_BYTES);
        assert_eq!(
            edge::strip(position(BUNDLE, 3, 4), &record).unwrap(),
            payload
        );
        let mut damaged = record;
        damaged[0] ^= 1;
        assert!(edge::strip(position(BUNDLE, 3, 4), &damaged).is_err());
    }

    #[test]
    fn background_slots_are_distinct_and_deterministic() {
        let first = (0..codes::SLOTS - BUNDLE.origins)
            .map(|slot| background(BUNDLE, BUNDLE.origins + slot))
            .collect::<Vec<_>>();
        let second = (0..codes::SLOTS - BUNDLE.origins)
            .map(|slot| background(BUNDLE, BUNDLE.origins + slot))
            .collect::<Vec<_>>();
        assert_eq!(first, second);
        let seen: BTreeSet<&Vec<u8>> = first.iter().collect();
        assert_eq!(seen.len(), first.len());
        assert_eq!(first[0].len(), BUNDLE.inner);
        assert_ne!(first[0], background(DIRECTORY, DIRECTORY.origins));
    }
}
