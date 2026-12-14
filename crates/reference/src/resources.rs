use crate::{Result, script::History};
use qoredb::handoff::branches::{Action, Edit, Rule};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, os::unix::fs::MetadataExt, path::Path};

#[derive(Serialize, Default)]
pub struct Footprint {
    files: u64,
    apparent: u64,
    allocated: u64,
}
impl Footprint {
    fn visit(&mut self, path: &Path) -> Result<()> {
        let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
        if meta.is_dir() {
            for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
                self.visit(&entry.map_err(|e| e.to_string())?.path())?;
            }
        } else if meta.is_file() {
            self.files += 1;
            self.apparent += meta.len();
            self.allocated += meta.blocks() * 512;
        } else {
            return Err("unexpected evidence path".into());
        }
        Ok(())
    }
    pub fn at(path: &Path) -> Result<Self> {
        let mut size = Self::default();
        size.visit(path)?;
        Ok(size)
    }
}

#[derive(Serialize)]
pub struct Resource {
    user_ticks: u64,
    system_ticks: u64,
    children_user_ticks: u64,
    children_system_ticks: u64,
    read_bytes: u64,
    write_bytes: u64,
    peak_rss_kib: u64,
}

fn field(s: &str, key: &str) -> Result<u64> {
    s.lines()
        .find_map(|l| l.strip_prefix(key))
        .and_then(|line| line.split_ascii_whitespace().next())
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("missing process field {key}"))
}
impl Resource {
    pub fn sample() -> Result<Self> {
        let io = fs::read_to_string("/proc/self/io").map_err(|e| e.to_string())?;
        let status = fs::read_to_string("/proc/self/status").map_err(|e| e.to_string())?;
        let stat = fs::read_to_string("/proc/self/stat").map_err(|e| e.to_string())?;
        let after = stat
            .rsplit_once(") ")
            .ok_or("missing command in process stat")?
            .1;
        let ticks = |i| {
            after
                .split_ascii_whitespace()
                .nth(i)
                .and_then(|s| s.parse::<u64>().ok())
                .ok_or("missing process time")
        };
        Ok(Self {
            user_ticks: ticks(11)?,
            system_ticks: ticks(12)?,
            children_user_ticks: ticks(13)?,
            children_system_ticks: ticks(14)?,
            read_bytes: field(&io, "read_bytes:")?,
            write_bytes: field(&io, "write_bytes:")?,
            peak_rss_kib: field(&status, "VmHWM:")?,
        })
    }
}

pub fn inventory(h: &History) -> Value {
    let erased: BTreeSet<_> = h
        .log
        .iter()
        .filter_map(|v| match v.intent.request.action {
            Action::Policy(Rule::Erase(k)) => Some(k),
            _ => None,
        })
        .collect();
    let mut versions = 0;
    let mut deleted = 0;
    let mut excluded = 0;
    let mut retained = 0;
    let mut updates = 0;
    for row in &h.log {
        let changes = row.effects();
        if !changes.is_empty() {
            updates += 1;
        }
        for doc in changes {
            versions += 1;
            if matches!(&doc.edit, Edit::Delete(_)) {
                deleted += 1;
            }
            let bytes = doc.edit.text().map_or(0, str::len);
            if erased.contains(&doc.key) {
                excluded += bytes;
            } else {
                retained += bytes;
            }
        }
    }
    json!({"positions":h.log.len(),"updates":updates,"versions":versions,"deletes":deleted,
        "retained_bytes":retained,"excluded_bytes":excluded,"mutation_bytes":retained+excluded})
}
