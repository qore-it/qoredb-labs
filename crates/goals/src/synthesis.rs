//! Find minimal observable distinctions for a fixed finite contract.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::canonical::sha256_hex;
use crate::model::validate_token;
use crate::{GoalError, TaskKey};

pub mod certification;
pub mod delivery;
pub mod exchange;
pub mod freeze;
pub mod resident;
pub mod verdict;

const MAX_CHANNELS: usize = 12;
const MAX_WORLDS: usize = 2048;
const MAX_CONTROLS: usize = 32;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    schema: String,
    task: TaskKey,
    loss_budget: u32,
    worlds: Vec<World>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct World {
    id: String,
    context: String,
    required: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    schema: String,
    target_sha256: String,
    channels: Vec<String>,
    controls: Vec<Control>,
    readings: Vec<Reading>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reading {
    id: String,
    values: Vec<Option<u32>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    name: String,
    channels: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Counterexample {
    pub worlds: [String; 2],
    pub required: [u32; 2],
    pub lost: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ControlReport {
    pub name: String,
    pub channels: Vec<String>,
    pub counterexample: Option<Counterexample>,
}

#[derive(Debug, Serialize)]
pub struct SearchReport {
    pub task: TaskKey,
    pub target_sha256: String,
    pub inventory_sha256: String,
    pub qualification_evidence: bool,
    pub worlds: usize,
    pub pairs_requiring_separation: usize,
    pub distinct_masks: usize,
    pub loss_budget: u32,
    pub subsets: usize,
    pub separating_subsets: usize,
    pub minimal_sets: Vec<Vec<String>>,
    pub controls: Vec<ControlReport>,
    pub impossible: Option<Counterexample>,
}

fn unique<'a>(label: &str, items: impl Iterator<Item = &'a String>) -> Result<(), GoalError> {
    let mut seen = BTreeSet::new();
    for id in items {
        validate_token(label, id)?;
        if !seen.insert(id) {
            return Err(GoalError::Invalid(format!("duplicate {label}: {id}")));
        }
    }
    Ok(())
}

fn validate(target: &Target, inventory: &Inventory) -> Result<Vec<usize>, GoalError> {
    target.task.validate()?;
    let size = inventory.channels.len();
    if target.schema != "qoredb-goals/target/v1"
        || inventory.schema != "qoredb-goals/channels/v1"
        || !(2..=MAX_WORLDS).contains(&target.worlds.len())
        || !(1..=MAX_CHANNELS).contains(&size)
        || !(1..=MAX_CONTROLS).contains(&inventory.controls.len())
        || inventory.readings.len() != target.worlds.len()
    {
        return Err(GoalError::Invalid(
            "invalid synthesis schema or dimensions".into(),
        ));
    }
    unique("world", target.worlds.iter().map(|w| &w.id))?;
    unique("channel", inventory.channels.iter())?;
    unique("control", inventory.controls.iter().map(|c| &c.name))?;
    for (w, r) in target.worlds.iter().zip(&inventory.readings) {
        validate_token("context", &w.context)?;
        if r.id != w.id || r.values.len() != size {
            return Err(GoalError::Invalid(format!(
                "misaligned readings for {}",
                w.id
            )));
        }
    }
    inventory
        .controls
        .iter()
        .map(|control| {
            unique("control channel", control.channels.iter())?;
            let mut mask = 0;
            for name in &control.channels {
                let i = inventory
                    .channels
                    .iter()
                    .position(|s| s == name)
                    .ok_or_else(|| GoalError::Invalid(format!("unknown channel {name}")))?;
                mask |= 1 << i;
            }
            Ok(mask)
        })
        .collect()
}

fn differing(a: &Reading, b: &Reading) -> usize {
    let mut mask = 0;
    for (bit, (x, y)) in a.values.iter().zip(&b.values).enumerate() {
        if x.is_some() && y.is_some() && x != y {
            mask |= 1 << bit;
        }
    }
    mask
}

fn names(channels: &[String], mask: usize) -> Vec<String> {
    channels
        .iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .map(|(_, s)| s.clone())
        .collect()
}

/// Only equality of opaque class labels within the same public context matters.
/// Passing this necessary information test does not establish a realizable protocol.
pub fn synthesize(target_bytes: &[u8], inventory_bytes: &[u8]) -> Result<SearchReport, GoalError> {
    let target: Target = serde_json::from_slice(target_bytes)?;
    let inventory: Inventory = serde_json::from_slice(inventory_bytes)?;
    if inventory.target_sha256 != sha256_hex(target_bytes) {
        return Err(GoalError::Invalid("mismatched synthesis target".into()));
    }
    let controls = validate(&target, &inventory)?;
    let worlds = &target.worlds;
    let channels = &inventory.channels;
    let subsets = 1usize << channels.len();
    let mut witnesses = vec![None; subsets];
    let mut pairs = 0;
    for (i, a) in worlds.iter().enumerate() {
        for (j, b) in worlds.iter().enumerate().skip(i + 1) {
            if a.context == b.context && a.required != b.required {
                pairs += 1;
                let mask = differing(&inventory.readings[i], &inventory.readings[j]);
                witnesses[mask].get_or_insert((i, j));
            }
        }
    }
    if pairs == 0 {
        return Err(GoalError::Invalid("no comparable distinct outcomes".into()));
    }
    let constraints: Vec<_> = witnesses
        .into_iter()
        .enumerate()
        .filter_map(|(mask, pair)| pair.map(|(i, j)| (mask, i, j)))
        .collect();
    // A loss can erase all distinctions for a pair iff at most k remain.
    let failures: Vec<_> = (0..subsets)
        .map(|set| {
            constraints
                .iter()
                .copied()
                .find(|(mask, _, _)| (set & mask).count_ones() <= target.loss_budget)
        })
        .collect();
    let explain = |set: usize| {
        failures[set].map(|(mask, i, j)| Counterexample {
            worlds: [worlds[i].id.clone(), worlds[j].id.clone()],
            required: [worlds[i].required, worlds[j].required],
            lost: names(channels, set & mask),
        })
    };
    let mut minimal_sets = Vec::new();
    for set in 1..subsets {
        if failures[set].is_some() {
            continue;
        }
        // Separation is monotone, so checking all one-channel removals suffices.
        if (0..channels.len()).all(|i| {
            let bit = 1 << i;
            set & bit == 0 || failures[set ^ bit].is_some()
        }) {
            minimal_sets.push(names(channels, set));
        }
    }
    let reports = inventory
        .controls
        .into_iter()
        .zip(controls)
        .map(|(control, set)| ControlReport {
            name: control.name,
            channels: control.channels,
            counterexample: explain(set),
        })
        .collect();
    Ok(SearchReport {
        task: target.task,
        target_sha256: inventory.target_sha256,
        inventory_sha256: sha256_hex(inventory_bytes),
        qualification_evidence: false,
        worlds: worlds.len(),
        pairs_requiring_separation: pairs,
        distinct_masks: constraints.len(),
        loss_budget: target.loss_budget,
        subsets,
        separating_subsets: failures.iter().filter(|f| f.is_none()).count(),
        minimal_sets,
        controls: reports,
        impossible: explain(subsets - 1),
    })
}
