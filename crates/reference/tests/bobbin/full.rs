//! Full independent audit and path walking.
use super::base;
use super::codec::{self, BobbinCapsule, CAPSULE_BYTES, TAPE_SECTOR};
use super::root::{IDENTITY_HEIGHT, Link, Meter, PathNode, RegionDesc, Result, Root, TAPE_HEIGHT};
use super::store::{self, BlobKind};
use crate::map::Map;
use std::collections::BTreeSet;
use std::path::Path;

// Whole-directory enumeration is confined to this independent oracle.
pub fn check_storage(trial: &super::plan::Trial, m: &mut Meter) -> Result<()> {
    fn walk(
        cold: &Path,
        link: Link,
        level: u8,
        names: bool,
        ids: &mut BTreeSet<u32>,
        m: &mut Meter,
    ) -> Result<()> {
        if !ids.insert(link.file) {
            return Err("aliased blob");
        }
        if level > 0 {
            let raw = store::read_blob(cold, link, BlobKind::Path, m, None)?;
            let node = PathNode::decode(raw.as_slice().try_into().map_err(|_| "path width")?)?;
            for &next in node.slots.iter().flatten() {
                walk(cold, next, level - 1, names, ids, m)?;
            }
        } else if names {
            let raw = store::read_blob(cold, link, BlobKind::Leaf, m, None)?;
            for p in RegionDesc::decode(&raw)?.pages {
                if !ids.insert(p.file) {
                    return Err("aliased page");
                }
            }
        }
        Ok(())
    }
    let mut live = BTreeSet::new();
    walk(
        &trial.cold,
        trial.root.identity,
        IDENTITY_HEIGHT,
        true,
        &mut live,
        m,
    )?;
    walk(
        &trial.cold,
        trial.root.tape,
        TAPE_HEIGHT,
        false,
        &mut live,
        m,
    )?;
    let expected: BTreeSet<_> = live
        .into_iter()
        .map(|id| trial.store.blob_path(id))
        .collect();
    let actual = std::fs::read_dir(trial.cold.join("blobs"))
        .map_err(|_| "blob directory")?
        .map(|e| e.map(|f| f.path()).map_err(|_| "blob entry"))
        .collect::<Result<BTreeSet<_>>>()?;
    if actual != expected {
        return Err("unaccounted blobs");
    }
    Ok(())
}

pub fn walk_path(
    cold: &Path,
    link: Link,
    level: u8,
    base: u32,
    out: &mut Vec<(u32, Link)>,
    m: &mut Meter,
) -> Result<()> {
    let bytes = store::read_blob(cold, link, BlobKind::Path, m, None)?;
    let node = PathNode::decode(bytes.as_slice().try_into().map_err(|_| "path width")?)?;
    if node.level != level {
        return Err("path level");
    }
    let width = 4u32.pow(u32::from(level - 1));
    for (j, slot) in node.slots.iter().enumerate() {
        let child_base = base + j as u32 * width;
        match slot {
            Some(child) if level > 1 => walk_path(cold, *child, level - 1, child_base, out, m)?,
            Some(child) => out.push((child_base, *child)),
            None => {}
        }
    }
    Ok(())
}

pub fn validate_files(
    root: &Root,
    cold: &Path,
    ordered: &[base::Capsule],
    m: &mut Meter,
) -> Result<()> {
    let coverage = root.coverage()?;
    if coverage != ordered.len() as u64 {
        return Err("root cut");
    }
    let mut counters = [0u32; codec::SHARDS];
    let mut expected_rows = Vec::with_capacity(ordered.len());
    let mut expected_by_region: Vec<Vec<(base::Id, u64)>> = vec![Vec::new(); codec::SHARDS];
    for (i, cap) in ordered.iter().enumerate() {
        codec::check_control(cap)?;
        let position = i as u64 + 1;
        if cap.position != position {
            return Err("ordered gap");
        }
        let region = base::shard(&cap.name);
        let slot = counters[region];
        let bobbin = BobbinCapsule::from_control(cap, region, slot);
        if slot as usize >= codec::MAX_REGION_MEMBERS {
            return Err("region bound");
        }
        counters[region] += 1;
        expected_rows.push((cap.name, bobbin, position));
        expected_by_region[region].push((cap.name, position));
    }
    for (i, front) in root.front.iter().enumerate() {
        let expected = expected_rows[root.through as usize + i];
        if front.name != expected.0 || front.capsule != expected.1 {
            return Err("front mismatch");
        }
        if expected.2 != root.through + i as u64 + 1 {
            return Err("front order");
        }
    }
    let mut tape_leaves = Vec::new();
    walk_path(cold, root.tape, TAPE_HEIGHT, 0, &mut tape_leaves, m)?;
    tape_leaves.sort_by_key(|(i, _)| *i);
    let expected_sectors = (coverage as usize * CAPSULE_BYTES).div_ceil(TAPE_SECTOR);
    if tape_leaves.len() != expected_sectors {
        return Err("tape sectors");
    }
    let mut tape = Vec::new();
    for (i, (index, link)) in tape_leaves.iter().enumerate() {
        if *index as usize != i {
            return Err("tape gap");
        }
        let bytes = store::read_blob(cold, *link, BlobKind::Tape, m, None)?;
        if bytes.len() != TAPE_SECTOR {
            return Err("tape shape");
        }
        tape.extend(bytes);
    }
    if tape[expected_rows.len() * CAPSULE_BYTES..]
        .iter()
        .any(|&b| b != 0)
    {
        return Err("tape padding");
    }
    for (raw, (_, expected, _)) in tape
        .as_chunks::<CAPSULE_BYTES>()
        .0
        .iter()
        .zip(&expected_rows)
    {
        if BobbinCapsule::decode(raw)? != *expected {
            return Err("tape mismatch");
        }
    }
    let mut identity_leaves = Vec::new();
    walk_path(
        cold,
        root.identity,
        IDENTITY_HEIGHT,
        0,
        &mut identity_leaves,
        m,
    )?;
    identity_leaves.sort_by_key(|(i, _)| *i);
    let expected_regions: BTreeSet<u32> = (0..codec::SHARDS)
        .filter(|&r| !expected_by_region[r].is_empty())
        .map(|r| r as u32)
        .collect();
    let present: BTreeSet<u32> = identity_leaves.iter().map(|(i, _)| *i).collect();
    if present != expected_regions {
        return Err("region coverage");
    }
    for (region, link) in identity_leaves {
        let region_usize = region as usize;
        let bytes = store::read_blob(cold, link, BlobKind::Leaf, m, None)?;
        let desc = RegionDesc::decode(&bytes)?;
        if desc.id as usize != region_usize {
            return Err("wrong region leaf");
        }
        let rows = &expected_by_region[region_usize];
        if desc.members as usize != rows.len() {
            return Err("region members");
        }
        let map = Map::decode(&desc.map).map_err(|_| "bad region map")?;
        if map.runs() as usize != desc.pages.len() {
            return Err("wrong map runs");
        }
        let mut index = 0usize;
        for (page_index, page) in desc.pages.iter().enumerate() {
            let entries = store::read_page(cold, *page, region_usize, m, None)?;
            for (name, ordinal) in entries {
                if index >= rows.len() || rows[index] != (name, ordinal) {
                    return Err("stable slot");
                }
                if base::shard(&name) != region_usize || usize::from(map.get(&name)) != page_index {
                    return Err("route mismatch");
                }
                m.names_checked += 1;
                m.map_results_checked += 1;
                index += 1;
            }
        }
        if index != rows.len() {
            return Err("omitted member");
        }
    }
    if root.front.is_empty() && root.through != coverage {
        return Err("flush cut");
    }
    Ok(())
}
