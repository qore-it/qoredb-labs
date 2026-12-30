//! Test-only independent reachability oracle over the selected tree and files.

use super::codec::{Ordinal, sha256};
use super::format::{Record, Unit, logical_digest};
use super::schema::{DOMAIN, LeaseWork, RUN_SIZE, first_seq, safe_relative};
use super::state::load_state;
use super::tree::{Node, PageKind, Slot, height_for_segments};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, Default, Serialize)]
pub struct OracleReport {
    pub checks: u64,
    pub reachable_nodes: u64,
    pub reachable_units: u64,
    pub reachable_bytes: u64,
    pub reachable_pages: u64,
    pub leased_pages: u64,
    pub leased_unreachable_pages: u64,
    pub retired_pending: u64,
    pub unselected_pending: u64,
    pub actual_files: u64,
    pub accounted_files: u64,
}

fn read_checked(
    root: &Path,
    path: &str,
    digest: [u8; 32],
    bytes_len: u64,
) -> Result<Vec<u8>, String> {
    let relative = safe_relative(path).ok_or_else(|| format!("unsafe path {path}"))?;
    let bytes =
        fs::read(root.join(relative)).map_err(|error| format!("missing {path}: {error}"))?;
    if bytes.len() as u64 != bytes_len {
        return Err(format!("length mismatch at {path}"));
    }
    if sha256(&bytes) != digest {
        return Err(format!("digest mismatch at {path}"));
    }
    Ok(bytes)
}

fn collect_files(dir: &Path, base: &Path, out: &mut BTreeSet<String>) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }
    let entries =
        fs::read_dir(dir).map_err(|error| format!("read dir {}: {error}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("dir entry: {error}"))?;
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, base, out)?;
        } else {
            let relative = path
                .strip_prefix(base)
                .map_err(|_| format!("outside root: {}", path.display()))?;
            let text = relative
                .to_str()
                .ok_or_else(|| format!("non-utf8 path: {}", path.display()))?;
            out.insert(text.replace('\\', "/"));
        }
    }
    Ok(())
}

struct Walk<'a> {
    root: &'a Path,
    reachable: BTreeMap<String, (u64, [u8; 32])>,
    leaf_segments: BTreeMap<u64, String>,
    records: Vec<Record>,
}

fn trace_node(
    walk: &mut Walk,
    level: u8,
    prefix: Ordinal,
    path: &str,
    digest: [u8; 32],
    bytes_len: u64,
) -> Result<(u64, u64), String> {
    if walk.reachable.contains_key(path) {
        return Err(format!("alias or cycle at {path}"));
    }
    let bytes = read_checked(walk.root, path, digest, bytes_len)?;
    let node = Node::decode(&bytes).map_err(|error| format!("decode {path}: {error:?}"))?;
    node.validate(DOMAIN, level, prefix)
        .map_err(|error| format!("validate {path}: {error:?}"))?;
    walk.reachable.insert(path.to_owned(), (bytes_len, digest));
    let mut nodes = 1u64;
    let mut units = 0u64;
    for (slot_index, slot) in node.slots.iter().enumerate() {
        let Some(slot) = slot else {
            continue;
        };
        match (level, slot) {
            (1, Slot::Unit(entry)) => {
                let expected_segment = prefix
                    .checked_add(slot_index as u128)
                    .ok_or_else(|| "segment overflow".to_owned())?;
                if entry.segment != expected_segment {
                    return Err(format!("leaf segment mismatch at {path}"));
                }
                if walk
                    .leaf_segments
                    .insert(expected_segment.0 as u64, entry.path.clone())
                    .is_some()
                {
                    return Err(format!("duplicate segment {}", expected_segment.0));
                }
                if walk.reachable.contains_key(&entry.path) {
                    return Err(format!("alias unit at {}", entry.path));
                }
                let unit_bytes = read_checked(walk.root, &entry.path, entry.digest, entry.bytes)?;
                let unit = Unit::decode(&unit_bytes)
                    .map_err(|error| format!("decode unit {}: {error:?}", entry.path))?;
                if unit.domain != DOMAIN || unit.segment != entry.segment {
                    return Err(format!("unit identity mismatch at {}", entry.path));
                }
                if unit.format != entry.format || unit.records.len() as u64 != entry.records {
                    return Err(format!("unit format/count mismatch at {}", entry.path));
                }
                if logical_digest(DOMAIN, entry.segment, &unit.records)
                    .map_err(|error| format!("logical digest: {error:?}"))?
                    != entry.logical_digest
                {
                    return Err(format!("logical digest mismatch at {}", entry.path));
                }
                let start = first_seq(entry.segment).map_err(|error| format!("{error:?}"))?;
                for (index, record) in unit.records.iter().enumerate() {
                    let seq = start
                        .checked_add(index as u128)
                        .ok_or_else(|| "record overflow".to_owned())?;
                    if record.seq != seq {
                        return Err(format!("record order gap at {}", entry.path));
                    }
                }
                walk.reachable
                    .insert(entry.path.clone(), (entry.bytes, entry.digest));
                walk.records.extend(unit.records);
                units += 1;
            }
            (
                l,
                Slot::Child {
                    path: child_path,
                    digest: child_digest,
                    bytes: child_bytes,
                },
            ) if l > 1 => {
                let width = super::tree::pow4(level - 1).map_err(|error| format!("{error:?}"))?;
                let child_prefix = prefix
                    .checked_add(slot_index as u128 * width)
                    .ok_or_else(|| "prefix overflow".to_owned())?;
                let (child_nodes, child_units) = trace_node(
                    walk,
                    level - 1,
                    child_prefix,
                    child_path,
                    *child_digest,
                    *child_bytes,
                )?;
                nodes += child_nodes;
                units += child_units;
            }
            _ => return Err(format!("bad slot at level {level} in {path}")),
        }
    }
    Ok((nodes, units))
}

pub fn verify(root: &Path, expected: &[Record]) -> Result<OracleReport, String> {
    let mut work_state = LeaseWork::default();
    let state = load_state(root, &mut work_state, DOMAIN)
        .map_err(|error| format!("state load: {error:?}"))?;
    let meta = &state.root;
    meta.validate(DOMAIN)
        .map_err(|error| format!("root validate: {error:?}"))?;
    if meta.height != height_for_segments(meta.segments).map_err(|error| format!("{error:?}"))? {
        return Err("height mismatch".to_owned());
    }
    let mut walk = Walk {
        root,
        reachable: BTreeMap::new(),
        leaf_segments: BTreeMap::new(),
        records: Vec::new(),
    };
    let (nodes, units) = trace_node(
        &mut walk,
        meta.height,
        Ordinal::ZERO,
        &meta.root_path,
        meta.root_digest,
        meta.root_bytes,
    )?;
    let reachable = &walk.reachable;
    let leaf_segments = &walk.leaf_segments;
    let records = &walk.records;
    if meta.segments != leaf_segments.len() as u64 {
        return Err(format!(
            "reachable segments {} != selected {}",
            leaf_segments.len(),
            meta.segments
        ));
    }
    for segment in 0..meta.segments {
        if !leaf_segments.contains_key(&segment) {
            return Err(format!("gap at segment {segment}"));
        }
    }
    if records.len() != expected.len() || records.as_slice() != expected {
        return Err(format!(
            "oracle records {} expected {}",
            records.len(),
            expected.len()
        ));
    }
    if records.len() as u64 != meta.records || meta.records != meta.segments * RUN_SIZE as u64 {
        return Err("record count mismatch".to_owned());
    }
    let reachable_paths: BTreeSet<String> = reachable.keys().cloned().collect();
    let mut accounted = reachable_paths.clone();
    let mut leased_pages = 0u64;
    let mut leased_unreachable = 0u64;
    for lease in state.leases.values() {
        for (path, page) in &lease.pages {
            let bytes = read_checked(root, path, page.digest, page.bytes)
                .map_err(|error| format!("lease {error}"))?;
            if page.kind == PageKind::Unit {
                let _ = Unit::decode(&bytes).map_err(|error| format!("lease unit: {error:?}"))?;
            } else {
                let _ = Node::decode(&bytes).map_err(|error| format!("lease node: {error:?}"))?;
            }
            leased_pages += 1;
            if !reachable_paths.contains(path) {
                leased_unreachable += 1;
            }
            accounted.insert(path.clone());
        }
    }
    for path in state.retired.keys() {
        if reachable_paths.contains(path) {
            return Err(format!("retired page still reachable: {path}"));
        }
        if state
            .leases
            .values()
            .any(|lease| lease.pages.contains_key(path))
        {
            // Debt is allowed only while still present on disk.
        }
        if !accounted.insert(path.clone()) {
            // Shared accounting is fine; existence is checked below.
        }
    }
    for path in &state.unselected {
        if reachable_paths.contains(path) {
            return Err(format!("unselected page reachable: {path}"));
        }
        accounted.insert(path.clone());
    }
    for path in &accounted {
        let relative = safe_relative(path).ok_or_else(|| format!("bad accounted {path}"))?;
        if !root.join(relative).exists() {
            return Err(format!("accounted page missing: {path}"));
        }
    }
    let mut actual = BTreeSet::new();
    collect_files(&root.join("pages"), root, &mut actual)?;
    collect_files(&root.join("units"), root, &mut actual)?;
    for path in &actual {
        if !accounted.contains(path) {
            return Err(format!("unaccounted file on disk: {path}"));
        }
    }
    for path in &accounted {
        if !actual.contains(path) {
            return Err(format!("accounted file absent on disk: {path}"));
        }
    }
    let reachable_bytes: u64 = reachable.values().map(|(bytes, _)| *bytes).sum();
    let reachable_pages = reachable.len() as u64;
    Ok(OracleReport {
        checks: 1,
        reachable_nodes: nodes,
        reachable_units: units,
        reachable_bytes,
        reachable_pages,
        leased_pages,
        leased_unreachable_pages: leased_unreachable,
        retired_pending: state.retired.len() as u64,
        unselected_pending: state.unselected.len() as u64,
        actual_files: actual.len() as u64,
        accounted_files: accounted.len() as u64,
    })
}
