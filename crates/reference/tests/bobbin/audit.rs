//! Independent transition validation and full two-direction audit.
use super::base;
use super::codec::{self, BobbinCapsule, Front, TAPE_SECTOR};
use super::install;
use super::plan::Proof;
use super::root::{
    IDENTITY_HEIGHT, Link, Meter, PathNode, RegionDesc, Result, Root, TAPE_HEIGHT, digest,
};
use super::store::{self, BlobKind};
use crate::map::Map;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub use super::full::{validate_files, walk_path};
pub fn validate_plan(
    before: &Root,
    after: &Root,
    cold: &Path,
    proof: &Proof,
    m: &mut Meter,
) -> Result<()> {
    let mut vm = Meter::default();
    let result = inner(before, after, cold, proof, &mut vm);
    m.validation_read_bytes += vm.blob_read_bytes;
    result
}

fn inner(before: &Root, after: &Root, cold: &Path, proof: &Proof, vm: &mut Meter) -> Result<()> {
    if before.ids != after.ids
        || Root::decode(&before.encode()?)? != *before
        || Root::decode(&after.encode()?)? != *after
    {
        return Err("bad root");
    }
    match proof {
        Proof::Append { name, capsule } => {
            validate_append(before, after, cold, *name, *capsule, vm)
        }
        Proof::Flush { front } => validate_flush(before, after, cold, front, vm),
        Proof::Relocate { region } => validate_relocate(before, after, cold, *region, vm),
    }
}

fn validate_path_allowed(
    cold: &Path,
    old: Option<Link>,
    new: Option<Link>,
    level: u8,
    base: u32,
    allowed: &BTreeSet<u32>,
    vm: &mut Meter,
) -> Result<()> {
    let span = 4u32.pow(u32::from(level));
    let touched = allowed.iter().any(|&i| i >= base && i < base + span);
    if !touched {
        return if old == new {
            Ok(())
        } else {
            Err("sibling changed")
        };
    }
    let old_node = match old {
        Some(link) => {
            let bytes = store::read_blob(cold, link, BlobKind::Path, vm, None)?;
            let node = PathNode::decode(bytes.as_slice().try_into().map_err(|_| "path width")?)?;
            if node.level != level {
                return Err("path level");
            }
            node
        }
        None => PathNode::empty(level),
    };
    let new_node = match new {
        Some(link) => {
            let bytes = store::read_blob(cold, link, BlobKind::Path, vm, None)?;
            let node = PathNode::decode(bytes.as_slice().try_into().map_err(|_| "path width")?)?;
            if node.level != level {
                return Err("path level");
            }
            node
        }
        None => return Err("missing new path"),
    };
    let width = 4u32.pow(u32::from(level - 1));
    for j in 0..4u32 {
        let child_base = base + j * width;
        let child_allowed = allowed
            .iter()
            .any(|&i| i >= child_base && i < child_base + width);
        if level == 1 {
            if child_allowed {
                if new_node.slots[j as usize].is_none() {
                    return Err("missing leaf");
                }
            } else if old_node.slots[j as usize] != new_node.slots[j as usize] {
                return Err("sibling changed");
            }
        } else if child_allowed {
            validate_path_allowed(
                cold,
                old_node.slots[j as usize],
                new_node.slots[j as usize],
                level - 1,
                child_base,
                allowed,
                vm,
            )?;
        } else if old_node.slots[j as usize] != new_node.slots[j as usize] {
            return Err("sibling changed");
        }
    }
    Ok(())
}

fn validate_append(
    before: &Root,
    after: &Root,
    cold: &Path,
    name: base::Id,
    capsule: BobbinCapsule,
    vm: &mut Meter,
) -> Result<()> {
    if before.through != after.through
        || before.identity != after.identity
        || after.front.len() != before.front.len() + 1
        || after.front.len() > codec::FRONT
    {
        return Err("wrong predecessor");
    }
    if after.front[..before.front.len()] != before.front[..] {
        return Err("front changed");
    }
    if after.front.last().copied() != Some(Front { name, capsule }) {
        return Err("front mismatch");
    }
    let position = before
        .coverage()?
        .checked_add(1)
        .ok_or("position overflow")?;
    if position > codec::MAX_TOTAL {
        return Err("total overflow");
    }
    if capsule.region as usize != base::shard(&name) {
        return Err("handle mismatch");
    }
    let region = base::shard(&name);
    let region_desc = store::read_region(cold, before, region, vm, None)?;
    let old_members = region_desc.as_ref().map_or(0, |(_, d)| d.members);
    let pending = before
        .front
        .iter()
        .filter(|f| base::shard(&f.name) == region)
        .count() as u32;
    let slot = old_members.checked_add(pending).ok_or("slot overflow")?;
    if capsule.slot != slot {
        return Err("handle mismatch");
    }
    // Check the affected region for an existing member without reading siblings.
    if region_desc.is_some() && has_member(cold, before, region, &name, vm)? {
        return Err("dup-member");
    }
    let start = (position as usize - 1) * codec::CAPSULE_BYTES;
    let first = (start / TAPE_SECTOR) as u32;
    let prefix = start % TAPE_SECTOR;
    let old_leaf = store::path_get(cold, before.tape, TAPE_HEIGHT, first, vm, None)?;
    let mut expected = Vec::new();
    if let Some(link) = old_leaf {
        if prefix == 0 {
            return Err("tape conflict");
        }
        let bytes = store::read_blob(cold, link, BlobKind::Tape, vm, None)?;
        if bytes.len() != TAPE_SECTOR || bytes[prefix..].iter().any(|&b| b != 0) {
            return Err("tape padding");
        }
        expected.extend_from_slice(&bytes[..prefix]);
    } else if prefix != 0 {
        return Err("tape gap");
    }
    expected.extend_from_slice(&capsule.encode());
    expected.resize(expected.len().div_ceil(TAPE_SECTOR) * TAPE_SECTOR, 0);
    let mut allowed = BTreeSet::new();
    for (i, block) in expected.as_chunks::<TAPE_SECTOR>().0.iter().enumerate() {
        let sector = first + i as u32;
        if i > 0 && store::path_get(cold, before.tape, TAPE_HEIGHT, sector, vm, None)?.is_some() {
            return Err("tape conflict");
        }
        let new_leaf = store::path_get(cold, after.tape, TAPE_HEIGHT, sector, vm, None)?
            .ok_or("missing leaf")?;
        let bytes = store::read_blob(cold, new_leaf, BlobKind::Tape, vm, None)?;
        if bytes.as_slice() != block || new_leaf.digest != digest(block) {
            return Err("wrong tape bytes");
        }
        allowed.insert(sector);
    }
    validate_path_allowed(
        cold,
        Some(before.tape),
        Some(after.tape),
        TAPE_HEIGHT,
        0,
        &allowed,
        vm,
    )?;
    if after.tape == before.tape {
        return Err("tape unchanged");
    }
    Ok(())
}

fn has_member(
    cold: &Path,
    root: &Root,
    region: usize,
    name: &base::Id,
    vm: &mut Meter,
) -> Result<bool> {
    let Some((_, desc)) = store::read_region(cold, root, region, vm, None)? else {
        return Ok(false);
    };
    if desc.pages.is_empty() {
        return Ok(false);
    }
    let map = Map::decode(&desc.map).map_err(|_| "bad region map")?;
    let label = usize::from(map.get(name));
    let page = *desc.pages.get(label).ok_or("bad label")?;
    let entries = store::read_page(cold, page, region, vm, None)?;
    Ok(entries.iter().any(|(key, _)| key == name))
}

fn validate_flush(
    before: &Root,
    after: &Root,
    cold: &Path,
    front: &[Front],
    vm: &mut Meter,
) -> Result<()> {
    if front.is_empty() || before.front != front || !after.front.is_empty() {
        return Err("flush boundary");
    }
    if after.through != before.coverage()? || after.coverage()? != before.coverage()? {
        return Err("flush boundary");
    }
    if after.tape != before.tape {
        return Err("tape changed");
    }
    if after.identity == before.identity {
        return Err("identity unchanged");
    }
    let mut grouped: BTreeMap<usize, Vec<(base::Id, u64, BobbinCapsule)>> = BTreeMap::new();
    for (i, item) in front.iter().enumerate() {
        let position = before
            .through
            .checked_add(i as u64 + 1)
            .ok_or("position wrap")?;
        let region = base::shard(&item.name);
        if item.capsule.region as usize != region {
            return Err("front handle");
        }
        if store::read_tape(cold, before, position, vm, None)? != item.capsule {
            return Err("front tape mismatch");
        }
        grouped
            .entry(region)
            .or_default()
            .push((item.name, position, item.capsule));
    }
    let allowed: BTreeSet<u32> = grouped.keys().map(|r| *r as u32).collect();
    validate_path_allowed(
        cold,
        Some(before.identity),
        Some(after.identity),
        IDENTITY_HEIGHT,
        0,
        &allowed,
        vm,
    )?;
    for (&region, additions) in &grouped {
        let expected = install::plan_region(cold, before, region, additions, vm)?;
        let new_leaf = store::path_get(
            cold,
            after.identity,
            IDENTITY_HEIGHT,
            region as u32,
            vm,
            None,
        )?
        .ok_or("missing leaf")?;
        let leaf_bytes = store::read_blob(cold, new_leaf, BlobKind::Leaf, vm, None)?;
        let desc = RegionDesc::decode(&leaf_bytes)?;
        if desc.id as usize != region
            || desc.members != expected.members
            || desc.map != expected.map
            || desc.pages.len() != expected.pages.len()
        {
            return Err("region changed");
        }
        let map = Map::decode(&desc.map).map_err(|_| "bad region map")?;
        for (i, (page, expect)) in desc.pages.iter().zip(&expected.pages).enumerate() {
            if expect.reused && expect.old != Some(*page) {
                return Err("off-path page");
            }
            let link = Link {
                file: page.file,
                digest: page.digest,
                bytes: codec::PAGE_BYTES as u32,
            };
            let bytes = store::read_blob(cold, link, BlobKind::Page, vm, None)?;
            if bytes.as_slice() != expect.bytes.as_slice()
                || page.digest != digest(expect.bytes.as_slice())
            {
                return Err("membership changed");
            }
            let entries = codec::decode_page(
                bytes.as_slice().try_into().map_err(|_| "page width")?,
                region,
            )?;
            for (name, _) in &entries {
                if base::shard(name) != region || usize::from(map.get(name)) != i {
                    return Err("wrong region member");
                }
            }
        }
    }
    Ok(())
}

fn validate_relocate(
    before: &Root,
    after: &Root,
    cold: &Path,
    region: u8,
    vm: &mut Meter,
) -> Result<()> {
    if before.through != after.through
        || before.front != after.front
        || before.tape != after.tape
        || before.identity == after.identity
    {
        return Err("relocation predecessor");
    }
    let region_usize = region as usize;
    let Some((old_leaf, old_desc)) = store::read_region(cold, before, region_usize, vm, None)?
    else {
        return Err("missing-route");
    };
    let allowed = BTreeSet::from([region as u32]);
    validate_path_allowed(
        cold,
        Some(before.identity),
        Some(after.identity),
        IDENTITY_HEIGHT,
        0,
        &allowed,
        vm,
    )?;
    let new_leaf = store::path_get(
        cold,
        after.identity,
        IDENTITY_HEIGHT,
        region as u32,
        vm,
        None,
    )?
    .ok_or("missing leaf")?;
    if new_leaf == old_leaf {
        return Err("relocation unchanged");
    }
    let leaf_bytes = store::read_blob(cold, new_leaf, BlobKind::Leaf, vm, None)?;
    let new_desc = RegionDesc::decode(&leaf_bytes)?;
    if new_desc.id != region
        || new_desc.members != old_desc.members
        || new_desc.map != old_desc.map
        || new_desc.pages.len() != old_desc.pages.len()
    {
        return Err("relocation shape");
    }
    for (old_page, new_page) in old_desc.pages.iter().zip(&new_desc.pages) {
        if old_page.file == new_page.file || old_page.digest != new_page.digest {
            return Err("relocation bytes");
        }
        let entries = store::read_page(cold, *old_page, region_usize, vm, None)?;
        let expected = codec::page_for(&entries, region_usize)?;
        let link = Link {
            file: new_page.file,
            digest: new_page.digest,
            bytes: codec::PAGE_BYTES as u32,
        };
        let bytes = store::read_blob(cold, link, BlobKind::Page, vm, None)?;
        if bytes.as_slice() != expected.as_slice() {
            return Err("relocation bytes");
        }
    }
    Ok(())
}
