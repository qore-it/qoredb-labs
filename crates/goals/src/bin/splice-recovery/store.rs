//! Synced file I/O, an append-only work journal and scoped byte counts.

use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::error::Error;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Ledger {
    pub writes: u64,
    pub bytes: u64,
    pub syncs: u64,
    pub reads: u64,
    pub read_bytes: u64,
    pub copies: u64,
    pub replay_positions: u64,
}

impl Ledger {
    pub fn write(&mut self, bytes: usize) {
        self.writes += 1;
        self.bytes += bytes as u64;
    }
    pub fn read(&mut self, bytes: usize) {
        self.reads += 1;
        self.read_bytes += bytes as u64;
    }
    pub fn sync(&mut self) {
        self.syncs += 1;
    }
    pub fn merge(&mut self, other: &Ledger) {
        self.writes += other.writes;
        self.bytes += other.bytes;
        self.syncs += other.syncs;
        self.reads += other.reads;
        self.read_bytes += other.read_bytes;
        self.copies += other.copies;
        self.replay_positions += other.replay_positions;
    }
    pub fn add_journal(&mut self, bytes: u64, lines: u64) {
        self.writes += lines;
        self.bytes += bytes;
        self.syncs += lines;
    }
}

/// File operations plus an optional append-only journal of cumulative counts.
/// SIGKILL leaves the last written line as the durable work record.
pub struct Meter {
    pub ledger: Ledger,
    journal: Option<PathBuf>,
}

impl Meter {
    pub fn new(journal: Option<PathBuf>) -> Result<Self> {
        if let Some(path) = &journal
            && let Some(parent) = path.parent()
        {
            fs::create_dir_all(parent)?;
        }
        Ok(Self {
            ledger: Ledger::default(),
            journal,
        })
    }
    pub fn put(&mut self, path: &Path, bytes: &[u8]) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = File::create(path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        self.ledger.write(bytes.len());
        self.ledger.sync();
        Ok(())
    }
    pub fn read(&mut self, path: &Path) -> Result<Vec<u8>> {
        let mut file = File::open(path)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        self.ledger.read(bytes.len());
        Ok(bytes)
    }
    pub fn read_at(&mut self, path: &Path, offset: u64, len: usize) -> Result<Vec<u8>> {
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes = vec![0; len];
        file.read_exact(&mut bytes)?;
        self.ledger.read(len);
        Ok(bytes)
    }
    pub fn read_opt(&mut self, path: &Path) -> Result<Option<Vec<u8>>> {
        match self.read(path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound) =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
    pub fn copy(&mut self, from: &Path, to: &Path) -> Result<()> {
        let bytes = self.read(from)?;
        self.put(to, &bytes)?;
        self.ledger.copies += 1;
        Ok(())
    }
    pub fn mark(&mut self, op: &str, extra: u64) -> Result<()> {
        let Some(path) = &self.journal else {
            return Ok(());
        };
        let line = serde_json::json!({"op": op, "extra": extra, "ledger": self.ledger});
        let mut bytes = serde_json::to_vec(&line)?;
        bytes.push(b'\n');
        let mut file = OpenOptions::new().create(true).append(true).open(path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        Ok(())
    }
}

pub fn fresh(path: &Path) -> Result<()> {
    fs::create_dir(path)
        .map_err(|error| format!("refusing to reuse {}: {error}", path.display()))?;
    Ok(())
}

pub fn ensure_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    Ok(())
}

pub fn read(path: &Path) -> Result<Vec<u8>> {
    Ok(fs::read(path)?)
}

pub fn read_opt(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub fn put(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

pub fn journal_totals(path: &Path) -> Result<(Ledger, u64, u64)> {
    let bytes = fs::read(path)?;
    let lines = bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .count() as u64;
    let last = bytes
        .split(|byte| *byte == b'\n')
        .rfind(|line| !line.is_empty())
        .ok_or("empty journal")?;
    let value: serde_json::Value = serde_json::from_slice(last)?;
    let mut ledger: Ledger = serde_json::from_value(value["ledger"].clone())?;
    ledger.add_journal(bytes.len() as u64, lines);
    Ok((ledger, bytes.len() as u64, lines))
}

pub fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            walk(&path, out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

pub fn files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    walk(dir, &mut out)?;
    out.sort();
    Ok(out)
}

pub fn manifest(dir: &Path, skip: &[&str]) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for path in files(dir)? {
        let relative = path.strip_prefix(dir)?.to_string_lossy().replace('\\', "/");
        if skip.contains(&relative.as_str()) {
            continue;
        }
        out.insert(relative, sha256_hex(&fs::read(&path)?));
    }
    Ok(out)
}

pub fn manifest_sha256(manifest: &BTreeMap<String, String>) -> String {
    sha256_hex(&serde_json::to_vec(manifest).expect("manifest serializes"))
}

pub fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        write!(out, "{byte:02x}").expect("hex to String");
    }
    out
}

pub fn unhex(text: &str) -> Result<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return Err("odd hex length".into());
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    for pair in text.as_bytes().as_chunks::<2>().0 {
        let high = (pair[0] as char).to_digit(16).ok_or("bad hex digit")?;
        let low = (pair[1] as char).to_digit(16).ok_or("bad hex digit")?;
        out.push((high * 16 + low) as u8);
    }
    Ok(out)
}

pub fn parse<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T> {
    Ok(serde_json::from_slice(bytes)?)
}
