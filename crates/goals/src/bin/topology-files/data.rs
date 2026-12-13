//! Deterministic canonical packets, manifests and raw packet file reads.

use super::code::{self, Layout, NODES, PACKET, ROWS};
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use std::{
    error::Error,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub struct Data {
    pub nodes: Vec<Vec<Vec<u8>>>,
}

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Same logical data for both layouts; only the parity packets differ.
pub fn canonical(layout: Layout) -> Data {
    let mut state = 0x0d1f_a9c3_5b6e_2407u64;
    let mut source = Vec::with_capacity(code::DATA_NODES * ROWS);
    for _ in 0..code::DATA_NODES * ROWS {
        let mut bytes = vec![0u8; PACKET];
        for chunk in bytes.chunks_mut(8) {
            let word = splitmix(&mut state).to_le_bytes();
            chunk.copy_from_slice(&word[..chunk.len()]);
        }
        source.push(bytes);
    }
    Data {
        nodes: code::encode(layout, &source),
    }
}

impl Data {
    pub fn packet(&self, node: usize, row: usize) -> &[u8] {
        &self.nodes[node][row]
    }

    /// Digest over the 16 packets of one node, in row order.
    pub fn digest_rows(&self, node: usize) -> Vec<String> {
        self.nodes[node].iter().map(|p| sha256_hex(p)).collect()
    }
}

#[derive(Serialize, Deserialize)]
pub struct Manifest {
    pub layout: String,
    pub digests: Vec<Vec<String>>,
}

impl Manifest {
    pub fn of(layout: Layout, data: &Data) -> Manifest {
        Manifest {
            layout: layout.name().to_string(),
            digests: (0..NODES).map(|node| data.digest_rows(node)).collect(),
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("manifest serializes")
    }

    pub fn check(&self, node: usize, row: usize, bytes: &[u8]) -> Result<()> {
        if bytes.len() != PACKET {
            return Err(format!("packet {node}/{row} is {} bytes", bytes.len()).into());
        }
        if self.digests[node][row] != sha256_hex(bytes) {
            return Err(format!("packet {node}/{row} fails its manifest checksum").into());
        }
        Ok(())
    }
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

pub fn zone_dir(root: &Path, node: usize) -> PathBuf {
    root.join(format!("zone-{node}"))
}

pub fn packet_path(root: &Path, node: usize, row: usize) -> PathBuf {
    zone_dir(root, node).join(format!("packet-{row}"))
}

pub fn write_zone(root: &Path, node: usize, packets: &[Vec<u8>]) -> Result<()> {
    let dir = zone_dir(root, node);
    fs::create_dir_all(&dir)?;
    for (row, packet) in packets.iter().enumerate() {
        put(&dir.join(format!("packet-{row}")), packet)?;
    }
    sync_dir(&dir)?;
    Ok(())
}

pub fn write_manifest(root: &Path, manifest: &Manifest) -> Result<Vec<u8>> {
    let bytes = manifest.bytes();
    put(&root.join("manifest.json"), &bytes)?;
    sync_dir(root)?;
    Ok(bytes)
}

pub fn read_packet(root: &Path, node: usize, row: usize) -> Result<Vec<u8>> {
    let bytes = fs::read(packet_path(root, node, row))?;
    if bytes.len() != PACKET {
        return Err(format!("packet {node}/{row} is {} bytes", bytes.len()).into());
    }
    Ok(bytes)
}

/// Raw packet reads counted per helper, with the contiguous runs they form.
#[derive(Default)]
pub struct ReadLog {
    pub packets: usize,
    pub bytes: u64,
    pub rows: Vec<Vec<usize>>,
}

pub fn runs(rows: &[usize]) -> usize {
    let mut sorted = rows.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut count = 0;
    for (index, row) in sorted.iter().enumerate() {
        if index == 0 || *row != sorted[index - 1] + 1 {
            count += 1;
        }
    }
    count
}

impl ReadLog {
    pub fn new() -> ReadLog {
        ReadLog {
            packets: 0,
            bytes: 0,
            rows: vec![Vec::new(); NODES],
        }
    }

    pub fn read(&mut self, root: &Path, node: usize, row: usize) -> Result<Vec<u8>> {
        let bytes = read_packet(root, node, row)?;
        self.packets += 1;
        self.bytes += bytes.len() as u64;
        self.rows[node].push(row);
        Ok(bytes)
    }

    pub fn run_counts(&self) -> [usize; NODES] {
        std::array::from_fn(|node| runs(&self.rows[node]))
    }
}
