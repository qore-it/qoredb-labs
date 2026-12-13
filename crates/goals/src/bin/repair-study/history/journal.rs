//! Durable two-copy tail journal, checkpoints and fork record.
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use super::{SCHEMA_FORK, SCHEMA_STATE, SCHEMA_TAIL, SLOTS, extent, fixture, model};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Counters {
    pub cold_bytes: u64,
    pub cold_packets: u32,
    pub cold_extents: u32,
    pub cold_digests: u32,
    pub cold_body_bytes: u64,
    pub cold_filler_bytes: u64,
    pub cold_semantic: u32,
    pub point_reads: u32,
    pub range_reads: u32,
    pub ranked_searches: u32,
    pub feed_txns: u32,
    pub fork_intents: u32,
    pub replacement_checks: u32,
    pub journal_bytes: u64,
    pub journal_syncs: u32,
    pub journal_entries: u32,
    pub checkpoint_bytes_read: u64,
    pub tail_bytes_read: u64,
    pub resume_checks: u32,
    pub state_bytes: u64,
    pub state_syncs: u32,
    pub dir_syncs: u32,
    pub fork_bytes: u64,
    pub fork_syncs: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Checkpoint {
    pub(super) schema: String,
    pub(super) applied: u32,
    pub(super) chain: String,
    pub(super) state: model::State,
    pub(super) commitment: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct TailEntry {
    pub(super) schema: String,
    pub(super) index: u32,
    pub(super) prev_chain: String,
    pub(super) chain: String,
    pub(super) digest: String,
    pub(super) action: Vec<model::Intent>,
    pub(super) commitment: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct ForkState {
    schema: String,
    pub(super) pin: u32,
    pub(super) intents: Vec<model::Intent>,
}

pub(super) struct Loaded {
    pub(super) state: model::State,
    pub(super) applied: u32,
    pub(super) chain: String,
    pub(super) entries: Vec<TailEntry>,
}

#[derive(Serialize)]
struct EntryBody<'a> {
    index: u32,
    prev_chain: &'a str,
    action: &'a [model::Intent],
    commitment: &'a str,
}

pub(super) fn entry_digest(
    index: u32,
    prev_chain: &str,
    action: &[model::Intent],
    commitment: &str,
) -> Result<String, String> {
    let body = EntryBody {
        index,
        prev_chain,
        action,
        commitment,
    };
    let json = serde_json::to_vec(&body).map_err(|e| e.to_string())?;
    Ok(sha256_hex(&json))
}

pub(super) fn pair_path(dir: &Path, slot: usize, name: &str) -> PathBuf {
    dir.join(SLOTS[slot]).join(name)
}

fn read_pair(dir: &Path, name: &str) -> Result<Vec<u8>, String> {
    let a = fs::read(pair_path(dir, 0, name)).map_err(|e| format!("live-a/{name}: {e}"))?;
    let b = fs::read(pair_path(dir, 1, name)).map_err(|e| format!("live-b/{name}: {e}"))?;
    if a != b {
        return Err(format!("live copies diverge: {name}"));
    }
    Ok(a)
}

fn sync_dir(path: &Path, c: &mut Counters) -> Result<(), String> {
    let dir = path.parent().ok_or("no parent directory")?;
    File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|e| format!("sync dir {}: {e}", dir.display()))?;
    c.dir_syncs += 1;
    Ok(())
}

pub(super) fn write_atomic(path: &Path, bytes: &[u8], c: &mut Counters) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    {
        let mut file = File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
        file.write_all(bytes)
            .map_err(|e| format!("{}: {e}", tmp.display()))?;
        file.sync_all()
            .map_err(|e| format!("sync {}: {e}", tmp.display()))?;
        c.state_syncs += 1;
        c.state_bytes += bytes.len() as u64;
    }
    fs::rename(&tmp, path).map_err(|e| format!("rename {}: {e}", path.display()))?;
    sync_dir(path, c)?;
    Ok(())
}

pub fn create(dir: &Path, state: model::State) -> Result<(), String> {
    if pair_path(dir, 0, "checkpoint.json").exists()
        || pair_path(dir, 1, "checkpoint.json").exists()
    {
        return Err(format!("{}: already initialized", dir.display()));
    }
    for slot in SLOTS {
        fs::create_dir_all(dir.join(slot))
            .map_err(|e| format!("create {}/{slot}: {e}", dir.display()))?;
        let tail = dir.join(slot).join("tail.jsonl");
        let file = File::create(&tail).map_err(|e| format!("{}: {e}", tail.display()))?;
        file.sync_all()
            .map_err(|e| format!("sync {}: {e}", tail.display()))?;
    }
    File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|e| format!("sync {}: {e}", dir.display()))?;
    let mut counters = Counters::default();
    let checkpoint = Checkpoint {
        schema: SCHEMA_STATE.into(),
        applied: 0,
        chain: extent::root_chain(),
        commitment: state.commitment(),
        state: state.hot(),
    };
    let bytes = serde_json::to_vec(&checkpoint).map_err(|e| e.to_string())?;
    for slot in 0..2 {
        write_atomic(
            &pair_path(dir, slot, "checkpoint.json"),
            &bytes,
            &mut counters,
        )?;
    }
    Ok(())
}

pub(super) fn load(
    dir: &Path,
    base: model::State,
    counters: &mut Counters,
) -> Result<Loaded, String> {
    let raw = read_pair(dir, "checkpoint.json")?;
    counters.checkpoint_bytes_read += raw.len() as u64 * 2;
    let checkpoint: Checkpoint = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    if checkpoint.schema != SCHEMA_STATE {
        return Err("checkpoint schema".into());
    }
    let state = base.attach(checkpoint.state)?;
    if state.commitment() != checkpoint.commitment {
        return Err("checkpoint commitment".into());
    }
    let tail = read_pair(dir, "tail.jsonl")?;
    counters.tail_bytes_read += tail.len() as u64 * 2;
    counters.resume_checks += 1;
    let mut entries = vec![];
    let mut chain = extent::root_chain();
    for (line_no, line) in tail
        .split(|b| *b == b'\n')
        .filter(|l| !l.is_empty())
        .enumerate()
    {
        let entry: TailEntry = serde_json::from_slice(line).map_err(|e| e.to_string())?;
        if entry.schema != SCHEMA_TAIL || entry.index != line_no as u32 || entry.prev_chain != chain
        {
            return Err(format!("tail entry {line_no}: order or chain"));
        }
        let digest = entry_digest(
            entry.index,
            &entry.prev_chain,
            &entry.action,
            &entry.commitment,
        )?;
        if digest != entry.digest {
            return Err(format!("tail entry {line_no}: digest"));
        }
        chain = sha256_hex(format!("{}|{}", entry.prev_chain, digest).as_bytes());
        if chain != entry.chain {
            return Err(format!("tail entry {line_no}: chain digest"));
        }
        if line_no >= fixture::ACTIONS || entry.action != fixture::action(line_no) {
            return Err(format!("tail entry {line_no}: action differs from fixture"));
        }
        entries.push(entry);
    }
    if entries.len() != checkpoint.applied as usize
        || checkpoint.chain != chain
        || entries
            .last()
            .is_some_and(|e| e.commitment != checkpoint.commitment)
    {
        return Err("tail and installed checkpoint disagree".into());
    }
    counters.journal_entries += entries.len() as u32;
    Ok(Loaded {
        state,
        applied: entries.len() as u32,
        chain,
        entries,
    })
}
pub(super) fn load_fork(dir: &Path) -> Result<Option<ForkState>, String> {
    let a = pair_path(dir, 0, "fork.json");
    let b = pair_path(dir, 1, "fork.json");
    match (a.exists(), b.exists()) {
        (false, false) => Ok(None),
        (true, false) | (false, true) => Err("fork copies diverge".into()),
        (true, true) => {
            let raw = read_pair(dir, "fork.json")?;
            let fork: ForkState = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
            if fork.schema != SCHEMA_FORK || fork.pin != fixture::PIN {
                return Err("fork schema".into());
            }
            Ok(Some(fork))
        }
    }
}

fn write_fork(dir: &Path, fork: &ForkState, c: &mut Counters) -> Result<(), String> {
    let bytes = serde_json::to_vec(fork).map_err(|e| e.to_string())?;
    for slot in 0..2 {
        let path = pair_path(dir, slot, "fork.json");
        let tmp = path.with_extension("tmp");
        let mut file = File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
        file.write_all(&bytes).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
        sync_dir(&path, c)?;
        c.fork_bytes += bytes.len() as u64;
        c.fork_syncs += 1;
    }
    Ok(())
}

pub(super) fn manage_fork(
    dir: &Path,
    index: usize,
    c: &mut Counters,
) -> Result<Option<ForkState>, String> {
    if index < fixture::PRIVATE_FIRST as usize {
        return Ok(None);
    }
    let mut fork = load_fork(dir)?.unwrap_or(ForkState {
        schema: SCHEMA_FORK.into(),
        pin: fixture::PIN,
        intents: vec![],
    });
    let expected = index - fixture::PRIVATE_FIRST as usize;
    if !fixture::private_intents().starts_with(&fork.intents) {
        return Err("unrelated private history".into());
    }
    if fork.intents.len() == expected {
        fork.intents.push(fixture::private_intent(index));
        write_fork(dir, &fork, c)?;
    } else if fork.intents.len() != expected + 1 {
        return Err(format!(
            "fork order: {} intents at index {index}",
            fork.intents.len()
        ));
    }
    Ok(Some(fork))
}
