use qoredb_goals::canonical::sha256_hex;
use std::collections::BTreeSet;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use super::format::{
    BuildStats, GroupHeader, GroupKey, Member, OpenStats, QueryStats, Refusal, Result,
};

pub const SCHEMA: &str = "qoredb-reference/score-bands/model/v1";

pub trait ReadMeter {
    fn read_bytes(&mut self, bytes: usize);
    fn probe(&mut self);
}

impl ReadMeter for OpenStats {
    fn read_bytes(&mut self, bytes: usize) {
        OpenStats::read_bytes(self, bytes);
    }

    fn probe(&mut self) {
        self.probes += 1;
    }
}

impl ReadMeter for QueryStats {
    fn read_bytes(&mut self, bytes: usize) {
        self.files_read += 1;
        self.bytes_read += bytes as u64;
    }

    fn probe(&mut self) {
        self.files_probed += 1;
    }
}

impl ReadMeter for BuildStats {
    fn read_bytes(&mut self, bytes: usize) {
        self.files_read += 1;
        self.bytes_read += bytes as u64;
    }

    fn probe(&mut self) {
        self.probes += 1;
    }
}

pub fn manifest_path(root: &Path) -> PathBuf {
    root.join("manifest.jsonl")
}

pub fn meta_path(root: &Path) -> PathBuf {
    root.join("meta.json")
}

pub fn totals_path(root: &Path, cut: u64) -> PathBuf {
    root.join("totals").join(format!("{cut:020}.json"))
}

pub fn tx_path(root: &Path, cut: u64) -> PathBuf {
    root.join("transactions").join(format!("{cut:020}.json"))
}

pub fn doc_path(root: &Path, transaction: u64, ordinal: u16) -> PathBuf {
    root.join("docs")
        .join(format!("{transaction:020}_{ordinal:03}.json"))
}

pub fn entity_path(root: &Path, entity: &str) -> PathBuf {
    root.join("entities")
        .join(format!("{}.json", sha256_hex(entity.as_bytes())))
}

pub fn term_dir(root: &Path, term: &str) -> PathBuf {
    root.join("terms").join(sha256_hex(term.as_bytes()))
}

pub fn keys_path(root: &Path, term: &str) -> PathBuf {
    term_dir(root, term).join("keys.jsonl")
}

pub fn group_dir(root: &Path, key: &GroupKey) -> PathBuf {
    term_dir(root, &key.term).join("groups").join(format!(
        "{}_{}_{}",
        key.view.label(),
        key.frequency,
        key.length
    ))
}

pub fn snapshot_path(root: &Path, key: &GroupKey, cut: u64) -> PathBuf {
    group_dir(root, key).join(format!("v{cut:020}.jsonl"))
}

pub fn write_bytes(path: &Path, bytes: &[u8], stats: &mut BuildStats) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)?;
    stats.files_written += 1;
    stats.bytes_written += bytes.len() as u64;
    Ok(())
}

pub fn append_bytes(path: &Path, bytes: &[u8], stats: &mut BuildStats) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(bytes)?;
    stats.files_written += 1;
    stats.bytes_written += bytes.len() as u64;
    Ok(())
}

pub fn read_metered(path: &Path, meter: &mut dyn ReadMeter) -> Result<Option<Vec<u8>>> {
    meter.probe();
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Refusal::Io(error.to_string())),
    };
    meter.read_bytes(bytes.len());
    Ok(Some(bytes))
}

pub fn encode_group(header: &GroupHeader, members: &BTreeSet<Member>) -> Result<Vec<u8>> {
    let mut out = serde_json::to_vec(header).map_err(|_| Refusal::Gap("group header encode"))?;
    out.push(b'\n');
    for member in members {
        serde_json::to_writer(&mut out, member).map_err(|_| Refusal::Gap("group member encode"))?;
        out.push(b'\n');
    }
    Ok(out)
}

fn split_header(bytes: &[u8]) -> Result<(&[u8], &[u8])> {
    let Some(pos) = bytes.iter().position(|&b| b == b'\n') else {
        return Err(Refusal::Gap("missing group header line"));
    };
    Ok((&bytes[..pos], &bytes[pos + 1..]))
}

pub fn parse_header(line: &[u8]) -> Result<GroupHeader> {
    serde_json::from_slice(line).map_err(|_| Refusal::Gap("invalid group header"))
}

pub fn parse_member(line: &[u8]) -> Result<Member> {
    serde_json::from_slice(line).map_err(|_| Refusal::Gap("invalid group member"))
}

pub fn parse_group(bytes: &[u8]) -> Result<(GroupHeader, Vec<Member>)> {
    let (head, rest) = split_header(bytes)?;
    let header = parse_header(head)?;
    if header.count > 10_000_000 {
        return Err(Refusal::Gap("unbounded group count"));
    }
    let mut members = Vec::with_capacity(header.count as usize);
    for line in rest.split(|&b| b == b'\n') {
        if line.is_empty() {
            continue;
        }
        members.push(parse_member(line)?);
    }
    if members.len() as u64 != header.count {
        return Err(Refusal::Gap("group count disagrees with members"));
    }
    Ok((header, members))
}
