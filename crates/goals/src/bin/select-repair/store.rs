//! Coded stripes, outer guards, installation and counted physical reads.

use crate::codes;
use crate::inputs;
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::edge;
use qoredb_goals::edge_space::GUARD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const PADDING: &[u8] = b"qoredb-select-024/padding/v1";
const ROOT: &[u8] = b"qoredb-select-024/stripe-root/v1";

#[derive(Clone, Copy)]
pub struct Shape {
    pub name: &'static str,
    pub inner: usize,
    pub source: &'static str,
}

pub const DATA: Shape = Shape {
    name: "data",
    inner: inputs::INNER,
    source: inputs::DATA_SOURCE,
};

pub const AUX: Shape = Shape {
    name: "aux",
    inner: inputs::INDEX_PAGE,
    source: inputs::AUX_SOURCE,
};

impl Shape {
    pub fn physical(&self) -> usize {
        self.inner + GUARD
    }
}

pub struct Stripe {
    pub shape: Shape,
    pub origins: usize,
    pub payload: Vec<Vec<Vec<u8>>>,
    pub padding_slots: usize,
    pub padding_sha256: String,
}

impl Stripe {
    pub fn symbol(&self, node: usize, row: usize) -> &[u8] {
        &self.payload[node][row]
    }
}

pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(out, "{byte:02x}").expect("writing to String cannot fail");
    }
    out
}

fn stream(shape: Shape, slot: usize, nonce: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(shape.inner + 32);
    let mut counter = 0u64;
    while out.len() < shape.inner {
        let mut hasher = Sha256::new();
        hasher.update(PADDING);
        hasher.update(shape.name.as_bytes());
        hasher.update((slot as u64).to_le_bytes());
        hasher.update(nonce.to_le_bytes());
        hasher.update(counter.to_le_bytes());
        out.extend_from_slice(hasher.finalize().as_slice());
        counter += 1;
    }
    out.truncate(shape.inner);
    out
}

/// Build a coded stripe from real origins plus deterministic, distinct padding.
pub fn build(shape: Shape, origins: &[Vec<u8>]) -> Result<Stripe> {
    if origins.len() > codes::SLOTS {
        return Err(format!(
            "{} has {} origins, one stripe holds at most {}",
            shape.name,
            origins.len(),
            codes::SLOTS
        )
        .into());
    }
    if origins.iter().any(|slot| slot.len() != shape.inner) {
        return Err(format!("{} origin width differs", shape.name).into());
    }
    let mut used: BTreeSet<String> = origins.iter().map(|slot| sha256_hex(slot)).collect();
    let mut slots = origins.to_vec();
    let mut hasher = Sha256::new();
    for slot in origins.len()..codes::SLOTS {
        let mut nonce = 0u64;
        loop {
            let payload = stream(shape, slot, nonce);
            if used.insert(sha256_hex(&payload)) {
                hasher.update(&payload);
                slots.push(payload);
                break;
            }
            nonce += 1;
        }
    }
    let padding_slots = slots.len() - origins.len();
    Ok(Stripe {
        shape,
        origins: origins.len(),
        payload: codes::encode(&slots, shape.inner),
        padding_slots,
        padding_sha256: hex(hasher.finalize().as_slice()),
    })
}

pub fn zone(root: &Path, shape: Shape, node: usize) -> PathBuf {
    root.join(shape.name).join(format!("zone-{node}"))
}

pub fn symbol_path(root: &Path, shape: Shape, node: usize, row: usize) -> PathBuf {
    zone(root, shape, node).join(format!("symbol-{row}"))
}

pub fn position(node: usize, row: usize) -> usize {
    node * codes::ROWS + row
}

pub fn record(shape: Shape, node: usize, row: usize, payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(shape.physical());
    bytes.extend_from_slice(&edge::guard(position(node, row), payload));
    bytes.extend_from_slice(payload);
    bytes
}

pub fn fresh(path: &Path) -> Result<()> {
    if path.exists() {
        return Err(format!("refusing to reuse {}", path.display()).into());
    }
    fs::create_dir_all(path)?;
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

pub fn install(root: &Path, stripes: &[Stripe; 2]) -> Result<()> {
    for stripe in stripes {
        let base = root.join(stripe.shape.name);
        fs::create_dir_all(&base)?;
        for node in 0..codes::NODES {
            let dir = zone(root, stripe.shape, node);
            fs::create_dir_all(&dir)?;
            for row in 0..codes::ROWS {
                put(
                    &symbol_path(root, stripe.shape, node, row),
                    &record(stripe.shape, node, row, stripe.symbol(node, row)),
                )?;
            }
            sync_dir(&dir)?;
        }
        sync_dir(&base)?;
    }
    sync_dir(root)
}

/// Physical read: the 64 B outer guard and the inner payload are both charged.
pub fn read_symbol(root: &Path, shape: Shape, node: usize, row: usize) -> Result<Vec<u8>> {
    let bytes = fs::read(symbol_path(root, shape, node, row))?;
    let inner = edge::strip(position(node, row), &bytes)?;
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

fn root(label: &[u8], hashes: &[String]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(ROOT);
    hasher.update(label);
    for digest in hashes {
        hasher.update((digest.len() as u64).to_le_bytes());
        hasher.update(digest.as_bytes());
    }
    hex(hasher.finalize().as_slice())
}

fn packets(stripe: &Stripe) -> Vec<String> {
    stripe
        .payload
        .iter()
        .flatten()
        .map(|packet| sha256_hex(packet))
        .collect()
}

pub fn report(stripe: &Stripe) -> Value {
    let payload = packets(stripe);
    let guards: Vec<String> = (0..codes::NODES)
        .flat_map(|node| (0..codes::ROWS).map(move |row| (node, row)))
        .map(|(node, row)| sha256_hex(&edge::guard(position(node, row), stripe.symbol(node, row))))
        .collect();
    let origin_sha256: Vec<String> = payload.iter().take(stripe.origins).cloned().collect();
    json!({
        "name": stripe.shape.name,
        "source": stripe.shape.source,
        "inner": stripe.shape.inner,
        "physical": stripe.shape.physical(),
        "origins": stripe.origins,
        "padding_slots": stripe.padding_slots,
        "padding_sha256": stripe.padding_sha256,
        "padding_distinct": true,
        "data_slots": codes::SLOTS,
        "parity_slots": codes::PARITY,
        "stored_bytes": codes::NODES * codes::ROWS * stripe.shape.physical(),
        "payload_root_sha256": root(b"payload", &payload),
        "guard_root_sha256": root(b"guard", &guards),
        "origin_sha256": origin_sha256
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small() -> Shape {
        Shape {
            name: "small",
            inner: 64,
            source: "test",
        }
    }

    #[test]
    fn outer_guard_round_trips_with_the_library_format() {
        let shape = small();
        let payload = vec![7u8; shape.inner];
        let bytes = record(shape, 3, 4, &payload);
        assert_eq!(bytes.len(), shape.inner + GUARD);
        assert_eq!(edge::strip(position(3, 4), &bytes).unwrap(), payload);
        let mut damaged = bytes;
        damaged[0] ^= 1;
        assert!(edge::strip(position(3, 4), &damaged).is_err());
    }

    #[test]
    fn padding_is_deterministic_and_distinct() {
        let shape = small();
        let origins: Vec<Vec<u8>> = (0..3)
            .map(|slot| vec![slot as u8 + 1; shape.inner])
            .collect();
        let first = build(shape, &origins).unwrap();
        let second = build(shape, &origins).unwrap();
        assert_eq!(first.origins, 3);
        assert_eq!(first.padding_slots, codes::SLOTS - 3);
        assert_eq!(first.padding_sha256, second.padding_sha256);
        let mut seen = BTreeSet::new();
        for node in 0..codes::NODES {
            for row in 0..codes::ROWS {
                assert!(seen.insert(sha256_hex(first.symbol(node, row))));
            }
        }
        assert_eq!(seen.len(), codes::NODES * codes::ROWS);
    }

    #[test]
    fn read_runs_count_contiguous_pages() {
        assert_eq!(runs(&[0, 1, 2, 5, 6]), 2);
        assert_eq!(runs(&[]), 0);
        assert_eq!(runs(&[3]), 1);
    }
}
