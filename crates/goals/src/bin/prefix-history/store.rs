//! Case bindings, layout schedules and synced file I/O.

use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use std::error::Error;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub const VOTERS: usize = 3;
pub const REQUIRED: usize = 2;
pub const POLICY: u64 = 2;
pub const STALE_POLICY: u64 = 1;
pub const POSITIONS: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layout {
    #[serde(rename = "Solo")]
    Solo,
    #[serde(rename = "Log")]
    Log,
    #[serde(rename = "Image")]
    Image,
}

impl Layout {
    pub fn name(self) -> &'static str {
        match self {
            Layout::Solo => "Solo",
            Layout::Log => "Log",
            Layout::Image => "Image",
        }
    }
    pub const ALL: [Layout; 3] = [Layout::Solo, Layout::Log, Layout::Image];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Workload {
    #[serde(rename = "Program")]
    Program,
    #[serde(rename = "Left")]
    Left,
    #[serde(rename = "Right")]
    Right,
}

impl Workload {
    pub fn name(self) -> &'static str {
        match self {
            Workload::Program => "Program",
            Workload::Left => "Left",
            Workload::Right => "Right",
        }
    }
    pub fn external(self) -> bool {
        !matches!(self, Workload::Program)
    }
    pub const ALL: [Workload; 3] = [Workload::Program, Workload::Left, Workload::Right];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stop {
    #[serde(rename = "Prepared")]
    Prepared,
    #[serde(rename = "Minority")]
    Minority,
    #[serde(rename = "Chosen")]
    Chosen,
    #[serde(rename = "Installed")]
    Installed,
    #[serde(rename = "Reply")]
    Reply,
}

impl Stop {
    pub fn name(self) -> &'static str {
        match self {
            Stop::Prepared => "Prepared",
            Stop::Minority => "Minority",
            Stop::Chosen => "Chosen",
            Stop::Installed => "Installed",
            Stop::Reply => "Reply",
        }
    }
    pub const ALL: [Stop; 5] = [
        Stop::Prepared,
        Stop::Minority,
        Stop::Chosen,
        Stop::Installed,
        Stop::Reply,
    ];
}

/// One wave per position for Solo; grouped waves for the log and image layouts.
pub fn schedule(layout: Layout, external: bool) -> Vec<Vec<u64>> {
    match layout {
        Layout::Solo => (1..=u64::from(POSITIONS)).map(|p| vec![p]).collect(),
        Layout::Log | Layout::Image if external => vec![vec![1, 2, 3, 4], vec![5, 6], vec![7, 8]],
        Layout::Log | Layout::Image => vec![vec![1, 2, 3, 4, 5, 6], vec![7, 8]],
    }
}

pub fn target_wave(layout: Layout, external: bool) -> usize {
    schedule(layout, external)
        .iter()
        .position(|wave| wave.contains(&5))
        .expect("position 5 belongs to exactly one wave")
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Case {
    pub schema: String,
    pub plan_sha256: String,
    pub protocol_sha256: String,
    pub layout: Layout,
    pub external: bool,
    pub stop: Stop,
    pub base_sha256: String,
    pub common_sha256: String,
    pub program_sha256: Option<String>,
    pub positions: u8,
}

pub fn load_case(dir: &Path) -> Result<Case> {
    Ok(serde_json::from_slice(&fs::read(dir.join("case.json"))?)?)
}

pub fn case_digest(dir: &Path) -> Result<String> {
    Ok(sha256_hex(&fs::read(dir.join("case.json"))?))
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Io {
    pub bytes: u64,
    pub syncs: u64,
}

#[derive(Clone, Copy, Debug)]
pub enum Cat {
    Frame,
    Install,
    Manifest,
    Candidate,
    PrivateRead,
    Repair,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Ledger {
    pub writes: u64,
    pub bytes: u64,
    pub syncs: u64,
    pub reads: u64,
    pub frame_bytes: u64,
    pub frame_syncs: u64,
    pub votes: u64,
    pub install_bytes: u64,
    pub install_syncs: u64,
    pub manifest_bytes: u64,
    pub candidate_bytes: u64,
    pub private_read_bytes: u64,
    pub journal_bytes: u64,
    pub journal_syncs: u64,
    pub source_bytes: u64,
    pub repair_bytes: u64,
    pub repair_votes: u64,
    pub replay_positions: u64,
    pub replay_bytes: u64,
}

impl Ledger {
    pub fn add(&mut self, cat: Cat, io: Io) {
        self.writes += 1;
        self.bytes += io.bytes;
        self.syncs += io.syncs;
        match cat {
            Cat::Frame => {
                self.frame_bytes += io.bytes;
                self.frame_syncs += io.syncs;
            }
            Cat::Install => {
                self.install_bytes += io.bytes;
                self.install_syncs += io.syncs;
            }
            Cat::Manifest => self.manifest_bytes += io.bytes,
            Cat::Candidate => self.candidate_bytes += io.bytes,
            Cat::PrivateRead => self.private_read_bytes += io.bytes,
            Cat::Repair => self.repair_bytes += io.bytes,
        }
    }

    pub fn read(&mut self, io: Io) {
        self.reads += 1;
        self.source_bytes += io.bytes;
    }

    pub fn merge(&mut self, other: &Ledger) {
        self.writes += other.writes;
        self.bytes += other.bytes;
        self.syncs += other.syncs;
        self.reads += other.reads;
        self.frame_bytes += other.frame_bytes;
        self.frame_syncs += other.frame_syncs;
        self.votes += other.votes;
        self.install_bytes += other.install_bytes;
        self.install_syncs += other.install_syncs;
        self.manifest_bytes += other.manifest_bytes;
        self.candidate_bytes += other.candidate_bytes;
        self.private_read_bytes += other.private_read_bytes;
        self.journal_bytes += other.journal_bytes;
        self.journal_syncs += other.journal_syncs;
        self.source_bytes += other.source_bytes;
        self.repair_bytes += other.repair_bytes;
        self.repair_votes += other.repair_votes;
        self.replay_positions += other.replay_positions;
        self.replay_bytes += other.replay_bytes;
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

pub fn put(path: &Path, bytes: &[u8]) -> Result<Io> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(Io {
        bytes: bytes.len() as u64,
        syncs: 1,
    })
}

pub fn append(path: &Path, bytes: &[u8]) -> Result<Io> {
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(Io {
        bytes: bytes.len() as u64,
        syncs: 1,
    })
}

pub fn atomic(dir: &Path, name: &str, bytes: &[u8]) -> Result<Io> {
    let temp = dir.join(format!(".{name}.tmp"));
    let mut io = put(&temp, bytes)?;
    fs::rename(&temp, dir.join(name))?;
    let sync = sync_dir(dir)?;
    io.syncs += sync.syncs;
    Ok(io)
}

pub fn sync_dir(dir: &Path) -> Result<Io> {
    File::open(dir)?.sync_all()?;
    Ok(Io { bytes: 0, syncs: 1 })
}

pub fn read(path: &Path) -> Result<Vec<u8>> {
    Ok(fs::read(path)?)
}

pub fn read_counted(path: &Path, ledger: &mut Ledger) -> Result<Vec<u8>> {
    let bytes = fs::read(path)?;
    ledger.read(Io {
        bytes: bytes.len() as u64,
        syncs: 0,
    });
    Ok(bytes)
}

pub fn read_if(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Exclusive writer token. A second live writer is refused; the parent reclaims
/// the token only after observing the first writer's death.
pub fn lock(path: &Path, writer: &str) -> Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("writer lock {path:?} exists: {error}"))?;
    file.write_all(writer.as_bytes())?;
    file.sync_all()?;
    Ok(())
}

pub fn voter(dir: &Path, voter: usize) -> PathBuf {
    dir.join(format!("voters/v{voter}"))
}

pub fn files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    if !dir.exists() {
        return Ok(out);
    }
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_file() {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}
