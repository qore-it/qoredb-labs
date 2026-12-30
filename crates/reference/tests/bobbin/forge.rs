//! Freshly sealed forged candidates against the staged transition.
use super::codec;
use super::install::{Plan, Trial};
use super::root::{IDENTITY_HEIGHT, Meter, PageDesc, PathNode, RegionDesc, Result, Root};
use super::store::{self, BlobKind};
use crate::map::Map;

fn write_forged_region(
    store: &mut store::Store,
    base: &Root,
    region: usize,
    desc: &RegionDesc,
    m: &mut Meter,
) -> Result<(Root, Vec<u32>)> {
    let bytes = desc.encode()?;
    let leaf = store.write_blob(BlobKind::Leaf, &bytes, m)?;
    let mut created = vec![leaf.file];
    let (identity, _, path_created) = store::path_update(
        store,
        base.identity,
        IDENTITY_HEIGHT,
        region as u32,
        leaf,
        m,
    )?;
    created.extend(path_created);
    let mut root = base.clone();
    root.identity = identity;
    Ok((root, created))
}

fn try_forged(trial: &mut Trial, plan: &Plan, after: Root, created: Vec<u32>) -> Result<()> {
    let forged = Plan {
        before: plan.before.clone(),
        after,
        policy: plan.policy,
        proof: plan.proof.clone(),
        created: created.clone(),
        superseded: Vec::new(),
    };
    let result = trial.publish(&forged);
    // These test-only corruptions were not issued by the publisher.
    assert_eq!(trial.abandon(&forged), Err("unissued plan"));
    for file in created {
        let path = trial.store.blob_path(file);
        let size = std::fs::metadata(&path).unwrap().len();
        std::fs::remove_file(path).unwrap();
        trial.meter.abandoned_files += 1;
        trial.meter.abandoned_bytes += size;
    }
    result
}

fn read_desc_for(trial: &mut Trial, root: &Root, region: usize) -> Result<RegionDesc> {
    let leaf = store::path_get(
        &trial.cold,
        root.identity,
        IDENTITY_HEIGHT,
        region as u32,
        &mut trial.meter,
        None,
    )?
    .ok_or("missing leaf")?;
    let bytes = store::read_blob(&trial.cold, leaf, BlobKind::Leaf, &mut trial.meter, None)?;
    RegionDesc::decode(&bytes)
}

pub fn read_desc_public(trial: &mut Trial, root: &Root, region: usize) -> Result<RegionDesc> {
    read_desc_for(trial, root, region)
}

pub fn forge_flush_rejections(
    trial: &mut Trial,
    plan: &Plan,
    region: u8,
) -> Result<Vec<&'static str>> {
    let mut refused = Vec::new();
    let base = plan.after.clone();
    let desc = read_desc_for(trial, &base, region as usize)?;
    let region_usize = region as usize;
    let page_index = desc
        .pages
        .iter()
        .enumerate()
        .rev()
        .find_map(|(i, page)| {
            let entries =
                store::read_page(&trial.cold, *page, region_usize, &mut trial.meter, None).ok()?;
            (entries.len() > 1).then_some(i)
        })
        .ok_or("no page to mutate")?;
    let old_page = desc.pages[page_index];
    let entries = store::read_page(&trial.cold, old_page, region_usize, &mut trial.meter, None)?;

    // Resealed omission of one member.
    let mut omitted = entries.clone();
    omitted.pop();
    let bytes = codec::page_for(&omitted, region_usize)?;
    let page_link = trial
        .store
        .write_blob(BlobKind::Page, &bytes, &mut trial.meter)?;
    let mut bad = desc.clone();
    bad.pages[page_index] = PageDesc {
        file: page_link.file,
        digest: page_link.digest,
    };
    let (after, mut created) = write_forged_region(
        &mut trial.store,
        &base,
        region_usize,
        &bad,
        &mut trial.meter,
    )?;
    created.insert(0, page_link.file);
    if let Err(error) = try_forged(trial, plan, after, created) {
        if matches!(
            error,
            "membership changed" | "region changed" | "off-path page"
        ) {
            refused.push("resealed_omission");
        } else {
            return Err(error);
        }
    } else {
        return Err("omission accepted");
    }

    // Resealed ordinal swap.
    let mut swapped = entries.clone();
    swapped.swap(0, 1);
    let bytes = codec::page_for(&swapped, region_usize)?;
    let page_link = trial
        .store
        .write_blob(BlobKind::Page, &bytes, &mut trial.meter)?;
    let mut bad = desc.clone();
    bad.pages[page_index] = PageDesc {
        file: page_link.file,
        digest: page_link.digest,
    };
    let (after, mut created) = write_forged_region(
        &mut trial.store,
        &base,
        region_usize,
        &bad,
        &mut trial.meter,
    )?;
    created.insert(0, page_link.file);
    if let Err(error) = try_forged(trial, plan, after, created) {
        if matches!(
            error,
            "membership changed" | "region changed" | "off-path page"
        ) {
            refused.push("resealed_ordinal_swap");
        } else {
            return Err(error);
        }
    } else {
        return Err("swap accepted");
    }

    // Resealed map misdirection (needs two pages in the changed region).
    if desc.pages.len() >= 2 {
        let mut items = Vec::new();
        for (i, page) in desc.pages.iter().enumerate() {
            let page_entries =
                store::read_page(&trial.cold, *page, region_usize, &mut trial.meter, None)?;
            let label = ((i + 1) % desc.pages.len()) as u8;
            for (name, _) in page_entries {
                items.push((name.to_vec(), label));
            }
        }
        let wrong = Map::build(&items, desc.pages.len() as u8).map_err(|_| "wrong map build")?;
        let mut bad = desc.clone();
        bad.map = wrong.encode();
        let (after, created) = write_forged_region(
            &mut trial.store,
            &base,
            region_usize,
            &bad,
            &mut trial.meter,
        )?;
        if let Err(error) = try_forged(trial, plan, after, created) {
            if error == "region changed" || error == "wrong map result" {
                refused.push("resealed_misdirection");
            } else {
                return Err(error);
            }
        } else {
            return Err("misdirection accepted");
        }
    }

    // Resealed pointer to a different existing page.
    if desc.pages.len() >= 2 {
        let mut bad = desc.clone();
        bad.pages[page_index] = desc.pages[(page_index + 1) % desc.pages.len()];
        let (after, created) = write_forged_region(
            &mut trial.store,
            &base,
            region_usize,
            &bad,
            &mut trial.meter,
        )?;
        if let Err(error) = try_forged(trial, plan, after, created) {
            if matches!(
                error,
                "membership changed" | "region changed" | "off-path page"
            ) {
                refused.push("resealed_pointer");
            } else {
                return Err(error);
            }
        } else {
            return Err("pointer accepted");
        }
    }

    // Freshly sealed sibling path change in the untouched region slot.
    let mut root_node = {
        let bytes = store::read_blob(
            &trial.cold,
            base.identity,
            BlobKind::Path,
            &mut trial.meter,
            None,
        )?;
        PathNode::decode(bytes.as_slice().try_into().map_err(|_| "path width")?)?
    };
    let level1_link = root_node.slots[0].ok_or("missing level1")?;
    let mut level1 = {
        let bytes = store::read_blob(
            &trial.cold,
            level1_link,
            BlobKind::Path,
            &mut trial.meter,
            None,
        )?;
        PathNode::decode(bytes.as_slice().try_into().map_err(|_| "path width")?)?
    };
    let sibling = if region == 0 { 1 } else { 0 };
    if level1.slots[sibling] == level1.slots[2] && level1.slots[2].is_none() {
        level1.slots[sibling] = Some(level1_link);
    } else {
        level1.slots[sibling] = level1.slots[2];
    }
    let level1_bytes = level1.encode()?;
    let level1_new = trial
        .store
        .write_blob(BlobKind::Path, &level1_bytes, &mut trial.meter)?;
    root_node.slots[0] = Some(level1_new);
    let root_bytes = root_node.encode()?;
    let root_new = trial
        .store
        .write_blob(BlobKind::Path, &root_bytes, &mut trial.meter)?;
    let mut after = base.clone();
    after.identity = root_new;
    let created = vec![level1_new.file, root_new.file];
    if let Err(error) = try_forged(trial, plan, after, created) {
        if error == "sibling changed" {
            refused.push("resealed_sibling");
        } else {
            return Err(error);
        }
    } else {
        return Err("sibling accepted");
    }
    Ok(refused)
}
