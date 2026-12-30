//! Changed-region compilation and byte-identical page reuse.
use super::base::{self, Id};
use super::codec::{self, BobbinCapsule, MAX_PAGES, MAX_REGION_MEMBERS, SLOTS_PER_PAGE};
use super::root::{Link, Meter, PageDesc, RegionDesc, Result, Root, admit_member};
use super::store::{self, BlobKind, Store};
use crate::map::Map;
use std::collections::BTreeSet;
use std::path::Path;

pub struct ExpectedPage {
    pub bytes: [u8; codec::PAGE_BYTES],
    pub old: Option<PageDesc>,
    pub reused: bool,
}

pub struct ExpectedRegion {
    pub region: u8,
    pub members: u32,
    pub pages: Vec<ExpectedPage>,
    pub map: Vec<u8>,
    pub old_leaf: Option<Link>,
}

pub struct RegionWrite {
    pub leaf: Link,
    pub created: Vec<u32>,
    pub superseded: Vec<u32>,
}

pub fn plan_region(
    cold: &Path,
    old_root: &Root,
    region: usize,
    additions: &[(Id, u64, BobbinCapsule)],
    m: &mut Meter,
) -> Result<ExpectedRegion> {
    if region >= codec::SHARDS {
        return Err("region bound");
    }
    let old = store::read_region(cold, old_root, region, m, None)?;
    let (old_leaf, old_members, old_pages, old_page_entries, mut entries) = match old {
        Some((leaf, desc)) => {
            let mut entries = Vec::with_capacity(desc.members as usize);
            let mut old_page_entries = Vec::with_capacity(desc.pages.len());
            for (page_index, page) in desc.pages.iter().enumerate() {
                let page_entries = store::read_page(cold, *page, region, m, None)?;
                let expected = if page_index + 1 == desc.pages.len() {
                    desc.members as usize - page_index * SLOTS_PER_PAGE
                } else {
                    SLOTS_PER_PAGE
                };
                if page_entries.len() != expected {
                    return Err("page occupancy");
                }
                for (name, ordinal) in &page_entries {
                    if *ordinal == 0 || *ordinal > old_root.through || base::shard(name) != region {
                        return Err("stable slot");
                    }
                    entries.push((*name, *ordinal));
                }
                old_page_entries.push(page_entries);
            }
            m.pages_scanned += desc.pages.len() as u64;
            (
                Some(leaf),
                desc.members,
                desc.pages,
                old_page_entries,
                entries,
            )
        }
        None => (None, 0, Vec::new(), Vec::new(), Vec::new()),
    };
    let mut seen: BTreeSet<Id> = entries.iter().map(|(name, _)| *name).collect();
    if seen.len() != entries.len() {
        return Err("duplicate member");
    }
    if entries.len() as u32 != old_members {
        return Err("region membership");
    }
    for (k, (name, ordinal, capsule)) in additions.iter().enumerate() {
        let slot = old_members.checked_add(k as u32).ok_or("slot overflow")?;
        if capsule.region as usize != region || capsule.slot != slot {
            return Err("handle mismatch");
        }
        admit_member(old_members + k as u32)?;
        if base::shard(name) != region || !seen.insert(*name) {
            return Err("dup-member");
        }
        if *ordinal == 0 || *ordinal > codec::MAX_TOTAL {
            return Err("ordinal bound");
        }
        entries.push((*name, *ordinal));
        m.names_checked += 1;
    }
    let members = u32::try_from(entries.len()).map_err(|_| "member overflow")?;
    if members as usize > MAX_REGION_MEMBERS || entries.len().div_ceil(SLOTS_PER_PAGE) > MAX_PAGES {
        return Err("region bound");
    }
    let pages_count = entries.len().div_ceil(SLOTS_PER_PAGE);
    if pages_count > MAX_PAGES {
        return Err("page overflow");
    }
    let mut pages = Vec::with_capacity(pages_count);
    let mut items = Vec::with_capacity(entries.len());
    for (page_index, chunk) in entries.chunks(SLOTS_PER_PAGE).enumerate() {
        let bytes = codec::page_for(chunk, region)?;
        let old_page = old_pages.get(page_index).copied();
        let reused = old_page.is_some()
            && old_page_entries
                .get(page_index)
                .is_some_and(|old| old.as_slice() == chunk);
        pages.push(ExpectedPage {
            bytes,
            old: old_page,
            reused,
        });
        for (name, _) in chunk {
            items.push((name.to_vec(), page_index as u8));
        }
    }
    let map = if pages.is_empty() {
        Vec::new()
    } else {
        let map = Map::build(&items, pages.len() as u8).map_err(|_| "map build")?;
        let encoded = map.encode();
        for (name, label) in &items {
            if usize::from(map.get(name)) != usize::from(*label) {
                return Err("wrong map result");
            }
        }
        m.map_results_checked += items.len() as u64;
        m.map_build_bytes += encoded.len() as u64;
        encoded
    };
    m.region_compiles += 1;
    Ok(ExpectedRegion {
        region: region as u8,
        members,
        pages,
        map,
        old_leaf,
    })
}

pub fn write_region(
    store: &mut Store,
    expected: &ExpectedRegion,
    m: &mut Meter,
) -> Result<RegionWrite> {
    let mut links = Vec::with_capacity(expected.pages.len());
    let mut created = Vec::new();
    let mut superseded = Vec::new();
    for page in &expected.pages {
        if page.reused {
            let old = page.old.ok_or("reuse without old page")?;
            links.push(old);
            continue;
        }
        let link = store.write_blob(BlobKind::Page, &page.bytes, m)?;
        created.push(link.file);
        links.push(PageDesc {
            file: link.file,
            digest: link.digest,
        });
        if let Some(old) = page.old {
            superseded.push(old.file);
        }
    }
    let desc = RegionDesc {
        id: expected.region,
        members: expected.members,
        pages: links,
        map: expected.map.clone(),
    };
    let bytes = desc.encode()?;
    let leaf = store.write_blob(BlobKind::Leaf, &bytes, m)?;
    created.push(leaf.file);
    if let Some(old) = expected.old_leaf {
        superseded.push(old.file);
    }
    Ok(RegionWrite {
        leaf,
        created,
        superseded,
    })
}
