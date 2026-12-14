//! Frozen data directory, the declared grid and the embedded protocol bytes.
use qoredb_goals::{
    canonical::sha256_hex,
    weave::{self, SHAPES},
};
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path};

use super::{COST, PLAN, PROTOCOL};
use crate::model;

pub type R<T> = Result<T, String>;
pub const ROOT: &str = "da14d31a77f7c0933f6a720bbdfe20bacc1a442b67eea85c1eeed88b54ff9ac6";

pub struct Frozen {
    pub root: String,
    pub hashes: BTreeMap<String, String>,
    pub plan: [u8; 32],
    pub protocol: [u8; 32],
    pub cost: [u8; 32],
}

pub fn check(data: &Path) -> R<Frozen> {
    let raw = fs::read(data.join("frozen.sha256")).map_err(|e| e.to_string())?;
    let root = sha256_hex(&raw);
    if root != ROOT {
        return Err("wrong frozen root".into());
    }
    let mut hashes = BTreeMap::new();
    for line in raw.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        let text = std::str::from_utf8(line).map_err(|_| "bad frozen line")?;
        let (hash, name) = text.split_once("  ").ok_or("bad frozen line")?;
        let bytes = fs::read(data.join(name)).map_err(|e| format!("{name}: {e}"))?;
        if sha256_hex(&bytes) != hash {
            return Err(format!("frozen artifact {name} changed"));
        }
        hashes.insert(name.into(), hash.into());
    }
    for (name, doc) in [
        ("weave.json", PLAN),
        ("protocol.md", PROTOCOL),
        ("cost.md", COST),
    ] {
        let bytes = fs::read(data.join(name)).map_err(|e| format!("{name}: {e}"))?;
        if bytes != doc {
            return Err(format!("{name} is not the embedded protocol"));
        }
    }
    let spec: Value = serde_json::from_slice(PLAN).map_err(|e| e.to_string())?;
    if spec["schema"] != "qoredb-weave/study/v1"
        || spec["shapes"] != serde_json::json!(SHAPES)
        || spec["layouts"] != serde_json::json!(weave::LAYOUTS)
        || spec["physical_runs"].as_u64() != Some(model::RUNS as u64)
        || spec["keys"].as_u64() != Some(model::KEYS as u64)
        || spec["branches"].as_u64() != Some(model::BRANCHES as u64)
        || spec["band"].as_u64() != Some(model::BAND as u64)
        || spec["record"].as_u64() != Some(5120)
        || spec["query"].as_u64() != Some(4096)
    {
        return Err("plan does not match the declared physical grid".into());
    }
    Ok(Frozen {
        root,
        hashes,
        plan: crate::store::hex32(&sha256_hex(PLAN))?,
        protocol: crate::store::hex32(&sha256_hex(PROTOCOL))?,
        cost: crate::store::hex32(&sha256_hex(COST))?,
    })
}
