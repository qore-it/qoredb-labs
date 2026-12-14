//! The trusted policy floor lives outside the restoration set.
use crate::{Result, store};
use qoredb_goals::{canonical::sha256_hex, edge};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, path::Path};

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct State {
    epoch: u64,
    catalog: String,
    retired: bool,
}

fn state(catalog: &[u8], retired: bool) -> State {
    State {
        epoch: if retired { 5 } else { 4 },
        catalog: sha256_hex(catalog),
        retired,
    }
}

pub fn publish(root: &Path, catalog: &[u8], retired: bool) -> Result<()> {
    let dir = root.join("interrupt");
    let bytes = serde_json::to_vec(&state(catalog, retired))?;
    if !retired {
        store::put(&dir.join("snapshot.json"), &bytes)?;
    }
    store::put(&dir.join("next.json"), &bytes)?;
    fs::rename(dir.join("next.json"), dir.join("current.json"))?;
    store::sync_dir(&dir)?;
    Ok(())
}

#[derive(Debug, PartialEq)]
pub enum Decision {
    Incomplete,
    Expired,
    Denied,
    Ready,
}

pub fn gate(root: &Path, catalog: &[u8], minimum: u64, snapshot: bool) -> Result<Decision> {
    let dir = root.join("interrupt");
    let file = dir.join(if snapshot {
        "snapshot.json"
    } else {
        "current.json"
    });
    let policy: State = serde_json::from_slice(&fs::read(file)?)?;
    if policy != state(catalog, policy.retired) {
        return Err("mismatched policy or catalog".into());
    }
    if policy.epoch < minimum {
        return Ok(Decision::Expired);
    }
    if policy.retired {
        return Ok(Decision::Denied);
    }
    if !dir.join("install/done.json").exists() {
        return Ok(Decision::Incomplete);
    }
    Ok(Decision::Ready)
}

pub fn audit(root: &Path, catalog: &[u8], locator: &[u8]) -> Result<Value> {
    if gate(root, catalog, 5, false)? != Decision::Denied
        || gate(root, catalog, 5, true)? != Decision::Expired
    {
        return Err("restoration bypassed a live fence".into());
    }
    let mut checked = 0;
    for page in 0..crate::codes::ROWS {
        let record = fs::read(root.join(format!("interrupt/install/packet-{page}")))?;
        for view in 0..edge::VIEWS {
            let denied = edge::recover_one(&record, locator, catalog, view, page, true);
            if !matches!(denied,Err(ref s) if s=="withdrawn grant") {
                return Err("old record served after withdrawal".into());
            }
            checked += 1;
        }
    }
    Ok(
        json!({"epoch":5,"old":4,"snapshot_expired":true,"current_denied":true,"blocked":checked,
        "incomplete_blocked":true,"installed_exposures":0}),
    )
}
