//! Repair 018 live history: durable ordered tail, private fork, lagging feed.
//!
//! Only hot changes are checkpointed. Cold facts come from the surviving packets.
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

#[path = "history/checks.rs"]
mod checks;
#[path = "history/controls.rs"]
mod controls;
#[path = "history/extent.rs"]
mod extent;
#[path = "history/fixture.rs"]
mod fixture;
#[path = "history/journal.rs"]
mod journal;
#[path = "history/model.rs"]
mod model;
#[path = "history/oracle.rs"]
mod oracle;
#[path = "history/packet.rs"]
mod packet;
#[path = "history/query.rs"]
mod query;

#[cfg(test)]
#[path = "history/tests.rs"]
mod tests;

pub use journal::Counters;

use checks::{fork_checks, query_checks};
use journal::{
    Checkpoint, TailEntry, entry_digest, load, load_fork, manage_fork, pair_path, write_atomic,
};

pub const EXTENT_BYTES: usize = 163840;
pub const PACKETS: usize = 8;
pub const PACKET_BYTES: usize = EXTENT_BYTES / PACKETS;
pub const HEADER_BYTES: usize = 64;
pub const PAYLOAD_BYTES: usize = PACKET_BYTES - HEADER_BYTES;
pub const EXTENTS: usize = 12;
pub const DOMAIN: u32 = 0x1800_6d42;

const ACTIONS: usize = fixture::ACTIONS;
const SCHEMA_STATE: &str = "qoredb-repair018/checkpoint/v1";
const SCHEMA_TAIL: &str = "qoredb-repair018/tail/v1";
const SCHEMA_FORK: &str = "qoredb-repair018/fork/v1";
const SCHEMA_STEP: &str = "qoredb-repair018/history/step/v1";
const SCHEMA_FINISH: &str = "qoredb-repair018/history/finish/v1";
const SLOTS: [&str; 2] = ["live-a", "live-b"];

pub fn create(dir: &Path, cold: &[Vec<u8>]) -> Result<(), String> {
    let (specs, _) = extent::validate_prefix(cold, EXTENTS - 1)?;
    journal::create(dir, base(&specs)?)
}

pub fn extent(index: usize) -> Vec<u8> {
    extent::build(index)
}

#[cfg(test)]
pub fn validate(cold: &[Vec<u8>]) -> Result<(), String> {
    extent::validate_prefix(cold, EXTENTS - 1)?;
    for (index, bytes) in cold.iter().enumerate() {
        if *bytes != extent(index) {
            return Err(format!("extent {index}: canonical bytes differ"));
        }
    }
    Ok(())
}

fn policy_value(policy: &model::Policy) -> Value {
    json!({
        "epoch": policy.epoch,
        "at": policy.at,
        "withdrawn_keys": &policy.withdrawn_keys,
        "withdrawn_terms": &policy.withdrawn_terms,
        "mode": "access-loss",
        "physical_purge": false,
    })
}

fn base(specs: &[extent::Spec]) -> Result<model::State, String> {
    let mut s = model::State::empty();
    for intent in specs.iter().flat_map(|s| &s.records) {
        s.apply(intent)?;
    }
    if s.through != fixture::BASE_CUT {
        return Err("incomplete cold cut".into());
    }
    Ok(s)
}

fn replay_specs(specs: &[extent::Spec], entries: &[TailEntry]) -> Result<oracle::Snapshot, String> {
    let mut snap = oracle::Snapshot::empty();
    for spec in specs {
        snap.apply_action(&spec.records)?;
    }
    for entry in entries {
        snap.apply_action(&entry.action)?;
    }
    Ok(snap)
}

pub fn step(dir: &Path, cold: &[Vec<u8>], index: usize) -> Result<Value, String> {
    if index >= ACTIONS {
        return Err(format!("index {index} out of range"));
    }
    if cold.len() != EXTENTS {
        return Err(format!(
            "missing extent: expected {EXTENTS}, got {}",
            cold.len()
        ));
    }
    let mut counters = Counters::default();
    let (specs, check) = extent::validate_prefix(cold, EXTENTS - 1)?;
    let loaded = load(dir, base(&specs)?, &mut counters)?;
    if index as u32 > loaded.applied {
        return Err(format!(
            "out-of-order: index {index} after {}",
            loaded.applied
        ));
    }
    counters.cold_extents += EXTENTS as u32;
    counters.cold_bytes += check.bytes;
    counters.cold_packets += check.packets;
    counters.cold_digests += check.digests;
    counters.cold_body_bytes += check.body_bytes;
    counters.cold_filler_bytes += check.filler_bytes;
    counters.cold_semantic += check.semantic;
    let prior = replay_specs(&specs, &loaded.entries[..index])?;
    let action = fixture::action(index);
    let mut post = prior.clone();
    post.apply_action(&action)?;
    let retry = (index as u32) < loaded.applied;
    if retry {
        let entry = loaded.entries.get(index).ok_or("retry entry missing")?;
        if post.commitment() != entry.commitment {
            return Err("retry commitment".into());
        }
        let prefix = loaded.state.prefix(post.through)?;
        if prefix.commitment() != entry.commitment {
            return Err("retry state prefix".into());
        }
        let fork = load_fork(dir)?
            .map(|fork| json!({"pin": fork.pin, "intents": fork.intents.len()}))
            .unwrap_or_else(|| json!({"pin": null}));
        return Ok(json!({
            "schema": SCHEMA_STEP,
            "index": index,
            "applied": false,
            "replayed": true,
            "through": loaded.state.through,
            "commitment": loaded.state.commitment(),
            "cold_commitment": post.commitment(),
            "tail": {"entries": loaded.applied, "digest": entry.digest, "chain": entry.chain},
            "policy": policy_value(&loaded.state.policy),
            "feed": {"cursor": loaded.state.feed_cursor, "digest": loaded.state.feed_digest},
            "fork": fork,
            "counters": counters,
            "checks": {"prior_state": 0, "post_state": 1, "queries": 0},
        }));
    }
    if loaded.state.commitment() != prior.commitment()
        || loaded.state.attempts != prior.attempts
        || loaded.state.through != prior.through
        || loaded.state.feed_digest != prior.feed_digest_through(loaded.state.feed_cursor)
    {
        return Err("prior state differs from cold oracle".into());
    }
    let mut state = loaded.state;
    for intent in &action {
        state.apply(intent)?;
    }
    if state.commitment() != post.commitment() || state.attempts != post.attempts {
        return Err("post state differs from cold oracle".into());
    }
    let queries = query_checks(&state, &post, index, &mut counters)?;
    let cursor_before = state.feed_cursor;
    let target = state.through.saturating_sub(fixture::feed_lag(index));
    let delivered = state.drain(target)?;
    let expected_feed = post.feed_slice(cursor_before, target);
    if delivered != expected_feed {
        return Err("feed delivery mismatch".into());
    }
    if state.feed_digest != post.feed_digest_through(target) {
        return Err("feed digest mismatch".into());
    }
    counters.feed_txns += delivered.len() as u32;
    let fork = manage_fork(dir, index, &mut counters)?;
    let fork_value = fork_checks(&state, &post, &fork, &mut counters)?;
    let digest = entry_digest(index as u32, &loaded.chain, &action, &state.commitment())?;
    let chain = sha256_hex(format!("{}|{}", loaded.chain, digest).as_bytes());
    let entry = TailEntry {
        schema: SCHEMA_TAIL.into(),
        index: index as u32,
        prev_chain: loaded.chain.clone(),
        chain: chain.clone(),
        digest,
        action: action.clone(),
        commitment: state.commitment(),
    };
    let mut line = serde_json::to_vec(&entry).map_err(|e| e.to_string())?;
    line.push(b'\n');
    for slot in 0..2 {
        let path = pair_path(dir, slot, "tail.jsonl");
        let mut file = OpenOptions::new()
            .append(true)
            .create(true)
            .open(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        file.write_all(&line).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
    }
    counters.journal_bytes += line.len() as u64 * 2;
    counters.journal_syncs += 2;
    let checkpoint = Checkpoint {
        schema: SCHEMA_STATE.into(),
        applied: loaded.applied + 1,
        chain: chain.clone(),
        commitment: state.commitment(),
        state: state.hot(),
    };
    let cp_bytes = serde_json::to_vec(&checkpoint).map_err(|e| e.to_string())?;
    for slot in 0..2 {
        write_atomic(
            &pair_path(dir, slot, "checkpoint.json"),
            &cp_bytes,
            &mut counters,
        )?;
    }
    let policy = policy_value(&state.policy);
    Ok(json!({
        "schema": SCHEMA_STEP,
        "index": index,
        "applied": true,
        "replayed": false,
        "through": state.through,
        "attempts": state.attempts,
        "commitment": state.commitment(),
        "prior_commitment": prior.commitment(),
        "cold_commitment": post.commitment(),
        "tail": {
            "entries": loaded.applied + 1,
            "applied": loaded.applied + 1,
            "entry_digest": entry.digest,
            "chain": chain,
        },
        "policy": policy,
        "feed": {"cursor": state.feed_cursor, "target": target, "digest": state.feed_digest},
        "fork": fork_value,
        "checks": {
            "prior_state": 1,
            "post_state": 1,
            "replacements": counters.replacement_checks,
            "queries": queries,
        },
        "counters": counters,
    }))
}

pub fn finish(dir: &Path, cold: &[Vec<u8>]) -> Result<Value, String> {
    if cold.len() != EXTENTS {
        return Err(format!(
            "missing extent: expected {EXTENTS}, got {}",
            cold.len()
        ));
    }
    let (specs, check) = extent::validate_prefix(cold, EXTENTS - 1)?;
    let mut counters = Counters {
        cold_extents: EXTENTS as u32,
        cold_bytes: check.bytes,
        cold_packets: check.packets,
        cold_digests: check.digests,
        cold_body_bytes: check.body_bytes,
        cold_filler_bytes: check.filler_bytes,
        cold_semantic: check.semantic,
        ..Counters::default()
    };
    let loaded = load(dir, base(&specs)?, &mut counters)?;
    if loaded.applied as usize != ACTIONS || loaded.entries.len() != ACTIONS {
        return Err(format!("incomplete history: {} actions", loaded.applied));
    }
    let oracle = replay_specs(&specs, &loaded.entries)?;
    let mut state = loaded.state;
    if state.commitment() != oracle.commitment()
        || state.attempts != oracle.attempts
        || state.through != oracle.through
    {
        return Err("final state differs from cold oracle".into());
    }
    let cursor_before = state.feed_cursor;
    let delivered = state.drain(state.through)?;
    if delivered != oracle.feed_slice(cursor_before, state.through) {
        return Err("final feed mismatch".into());
    }
    if state.feed_digest != oracle.feed_digest_through(state.through) {
        return Err("final feed digest".into());
    }
    counters.feed_txns += delivered.len() as u32;
    let queries = query_checks(&state, &oracle, ACTIONS - 1, &mut counters)?;
    let fork = load_fork(dir)?.ok_or("fork missing at finish")?;
    if fork.intents != fixture::private_intents() {
        return Err("final fork differs from fixture".into());
    }
    let fork = Some(fork);
    let fork_value = fork_checks(&state, &oracle, &fork, &mut counters)?;
    let checkpoint = Checkpoint {
        schema: SCHEMA_STATE.into(),
        applied: ACTIONS as u32,
        chain: loaded.chain.clone(),
        commitment: state.commitment(),
        state: state.hot(),
    };
    let cp_bytes = serde_json::to_vec(&checkpoint).map_err(|e| e.to_string())?;
    for slot in 0..2 {
        write_atomic(
            &pair_path(dir, slot, "checkpoint.json"),
            &cp_bytes,
            &mut counters,
        )?;
    }
    let tail_bytes = fs::metadata(pair_path(dir, 0, "tail.jsonl"))
        .map_err(|e| e.to_string())?
        .len()
        * 2;
    let tail = loaded.entries.last().ok_or("empty tail")?;
    let policy = policy_value(&state.policy);
    Ok(json!({
        "schema": SCHEMA_FINISH,
        "extents": EXTENTS,
        "base_cut": fixture::BASE_CUT,
        "actions": ACTIONS,
        "through": state.through,
        "attempts": state.attempts,
        "commitment": state.commitment(),
        "oracle_commitment": oracle.commitment(),
        "replacement_matches": state.commitment() == oracle.commitment(),
        "tail": {
            "entries": loaded.entries.len(),
            "last_index": tail.index,
            "last_digest": tail.digest,
            "chain": loaded.chain,
            "bytes": tail_bytes,
        },
        "policy": policy,
        "feed": {
            "cursor": state.feed_cursor,
            "delivered_now": delivered.len(),
            "digest": state.feed_digest,
        },
        "fork": fork_value,
        "checks": {"final_state": 1, "queries": queries, "replacements": counters.replacement_checks},
        "counters": counters,
    }))
}

pub fn controls(cold: &[Vec<u8>]) -> Result<Value, String> {
    controls::run(cold)
}
