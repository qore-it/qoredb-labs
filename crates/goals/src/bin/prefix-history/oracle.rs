//! Independent scan oracle over installed records.

use crate::format;
use crate::model::{self, Entry};
use crate::store::{Layout, Ledger};
use qoredb_goals::canonical::{canonical_json, sha256_hex};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Debug, Serialize)]
pub struct Scan {
    pub positions: u64,
    pub prefix_feed: String,
    pub prefix_state: String,
    pub feed_sha256: String,
    pub state_sha256: String,
    pub aborts: u64,
    pub reads: u64,
    pub state_view_match: bool,
}
pub fn scan(dir: &Path, layout: Layout, ledger: &mut Ledger) -> Result<Scan> {
    let entries = format::installed_entries(dir, layout, ledger)?;
    let mut values: BTreeMap<String, i64> = BTreeMap::new();
    let mut inserted: Vec<String> = Vec::new();
    let mut range_since: BTreeMap<String, u64> = BTreeMap::new();
    let mut withdrawn: BTreeSet<String> = BTreeSet::new();
    let mut snapshots: BTreeMap<u64, String> = BTreeMap::new();
    let mut feed: Vec<Entry> = Vec::new();
    let mut aborts = 0u64;
    let mut reads = 0u64;
    for (intent, entry) in &entries {
        if intent.position != feed.len() as u64 + 1
            || entry.id != intent.id
            || entry.position != intent.position
        {
            return Err("scan: noncontiguous or substituted position".into());
        }
        let (status, detail) = match &intent.op {
            model::Op::Add { key, delta } => {
                let value = values.get(key).copied().unwrap_or(0) + delta;
                values.insert(key.clone(), value);
                ("applied".to_string(), format!("add:{key}={value}"))
            }
            model::Op::Insert {
                range,
                key,
                value,
                also,
                observed_empty_at,
            } => {
                let since = range_since.get(range).copied().unwrap_or(0);
                if *observed_empty_at != since {
                    aborts += 1;
                    ("aborted".to_string(), "abort:stale-empty-range".to_string())
                } else if since != 0 {
                    aborts += 1;
                    ("aborted".to_string(), "abort:range-not-empty".to_string())
                } else {
                    let also_value = values.get(also).copied().unwrap_or(0) + 1;
                    values.insert(also.clone(), also_value);
                    values.insert(key.clone(), *value);
                    inserted.push(key.clone());
                    range_since.insert(range.clone(), intent.position);
                    (
                        "applied".to_string(),
                        format!("insert:{key}={value};{also}={also_value}"),
                    )
                }
            }
            model::Op::Observe { key } => {
                reads += 1;
                let detail = if withdrawn.contains(key) {
                    format!("read:{key}=withdrawn")
                } else {
                    format!("read:{key}={}", values.get(key).copied().unwrap_or(0))
                };
                ("observed".to_string(), detail)
            }
            model::Op::Fork { from } => {
                let digest = snapshots
                    .get(from)
                    .ok_or("scan: fork refers to an uncommitted snapshot")?;
                (
                    "forked".to_string(),
                    format!("fork:snapshot@{from}={digest}"),
                )
            }
            model::Op::Withdraw { key } => {
                withdrawn.insert(key.clone());
                ("withdrawn".to_string(), format!("withdraw:{key}"))
            }
        };
        if entry.status != status || entry.detail != detail {
            return Err(format!(
                "scan disagrees at position {}: stored {}/{} independent {status}/{detail}",
                intent.position, entry.status, entry.detail
            )
            .into());
        }
        snapshots.insert(
            intent.position,
            model::state_digest(&values, &inserted, &withdrawn),
        );
        feed.push(entry.clone());
    }
    let view = format::read_state(dir, ledger)?;
    Ok(Scan {
        positions: feed.len() as u64,
        prefix_feed: sha256_hex(&serde_json::to_vec(
            feed.get(..4).ok_or("incomplete prefix")?,
        )?),
        prefix_state: snapshots.get(&4).ok_or("missing snapshot")?.clone(),
        feed_sha256: sha256_hex(canonical_json(&feed)?.as_bytes()),
        state_sha256: model::state_digest(&values, &inserted, &withdrawn),
        aborts,
        reads,
        state_view_match: view.through == feed.len() as u64
            && view.values == values
            && view.inserted == inserted
            && view.withdrawn == withdrawn,
    })
}
