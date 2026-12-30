//! Region, page and tape reads plus forward/reverse lookups.
use super::base::{self, Id};
use super::codec::{self, BobbinCapsule, MAX_REGION_MEMBERS, SLOTS_PER_PAGE, TAPE_SECTOR};
use super::root::{self, IDENTITY_HEIGHT, Link, Meter, RegionDesc, Result, Root, TAPE_HEIGHT};
use super::store::{BlobKind, Guard, Store, path_get, path_update, read_blob};
use crate::map::Map;
use std::path::Path;

pub fn read_region(
    cold: &Path,
    root: &Root,
    region: usize,
    m: &mut Meter,
    mut guards: Option<&mut Vec<Guard>>,
) -> Result<Option<(Link, RegionDesc)>> {
    let Some(leaf) = path_get(
        cold,
        root.identity,
        IDENTITY_HEIGHT,
        region as u32,
        m,
        guards.as_deref_mut(),
    )?
    else {
        return Ok(None);
    };
    let bytes = read_blob(cold, leaf, BlobKind::Leaf, m, guards)?;
    let desc = RegionDesc::decode(&bytes)?;
    if desc.id as usize != region {
        return Err("wrong region leaf");
    }
    Ok(Some((leaf, desc)))
}

pub fn read_page(
    cold: &Path,
    desc: root::PageDesc,
    region: usize,
    m: &mut Meter,
    guards: Option<&mut Vec<Guard>>,
) -> Result<Vec<(Id, u64)>> {
    let link = Link {
        file: desc.file,
        digest: desc.digest,
        bytes: codec::PAGE_BYTES as u32,
    };
    let bytes = read_blob(cold, link, BlobKind::Page, m, guards)?;
    codec::decode_page(
        bytes.as_slice().try_into().map_err(|_| "page width")?,
        region,
    )
}

pub fn read_tape(
    cold: &Path,
    root: &Root,
    ordinal: u64,
    m: &mut Meter,
    mut guards: Option<&mut Vec<Guard>>,
) -> Result<BobbinCapsule> {
    if ordinal == 0 || ordinal > root.coverage()? {
        return Err("wrong-out");
    }
    let span = codec::span(ordinal)?;
    let mut out = [0; codec::CAPSULE_BYTES];
    for sector in span.start / TAPE_SECTOR..span.end.div_ceil(TAPE_SECTOR) {
        let link = path_get(
            cold,
            root.tape,
            TAPE_HEIGHT,
            sector as u32,
            m,
            guards.as_deref_mut(),
        )?
        .ok_or("missing-tape")?;
        let data = read_blob(cold, link, BlobKind::Tape, m, guards.as_deref_mut())?;
        if data.len() != TAPE_SECTOR {
            return Err("tape width");
        }
        let base = sector * TAPE_SECTOR;
        let lo = base.max(span.start);
        let hi = (base + TAPE_SECTOR).min(span.end);
        out[lo - span.start..hi - span.start].copy_from_slice(&data[lo - base..hi - base]);
    }
    BobbinCapsule::decode(&out)
}

pub struct TapeWrite {
    pub root: Link,
    pub created: Vec<u32>,
    pub superseded: Vec<u32>,
}

pub fn write_tape(
    store: &mut Store,
    root: &Root,
    position: u64,
    capsule: BobbinCapsule,
    m: &mut Meter,
) -> Result<TapeWrite> {
    let span = codec::span(position)?;
    let encoded = capsule.encode();
    let mut created = Vec::new();
    let mut superseded = Vec::new();
    let mut new_root = root.tape;
    for sector in span.start / TAPE_SECTOR..span.end.div_ceil(TAPE_SECTOR) {
        let old = path_get(&store.cold, root.tape, TAPE_HEIGHT, sector as u32, m, None)?;
        let base = sector * TAPE_SECTOR;
        let lo = base.max(span.start);
        let hi = (base + TAPE_SECTOR).min(span.end);
        let mut block = [0; TAPE_SECTOR];
        if let Some(link) = old {
            if lo == base {
                return Err("tape conflict");
            }
            let data = read_blob(&store.cold, link, BlobKind::Tape, m, None)?;
            if data.len() != TAPE_SECTOR || data[lo - base..].iter().any(|&b| b != 0) {
                return Err("tape padding");
            }
            block[..lo - base].copy_from_slice(&data[..lo - base]);
            superseded.push(link.file);
        } else if lo != base {
            return Err("tape gap");
        }
        block[lo - base..hi - base].copy_from_slice(&encoded[lo - span.start..hi - span.start]);
        let link = store.write_blob(BlobKind::Tape, &block, m)?;
        created.push(link.file);
        let (updated, prior, fresh) =
            path_update(store, new_root, TAPE_HEIGHT, sector as u32, link, m)?;
        new_root = updated;
        superseded.extend(prior);
        created.extend(fresh);
    }
    Ok(TapeWrite {
        root: new_root,
        created,
        superseded,
    })
}

pub fn lookup_forward(
    cold: &Path,
    root: &Root,
    name: &Id,
    m: &mut Meter,
    mut guards: Option<&mut Vec<Guard>>,
) -> Result<Option<(u64, base::Capsule)>> {
    if let Some((i, entry)) = root.front.iter().enumerate().find(|(_, f)| f.name == *name) {
        let position = root.through + i as u64 + 1;
        let (_, outcome) = lookup_ordinal(cold, root, position, m, guards)?;
        if outcome.name != entry.name {
            return Err("front name");
        }
        return Ok(Some((position, outcome)));
    }
    let region = base::shard(name);
    let Some((_, desc)) = read_region(cold, root, region, m, guards.as_deref_mut())? else {
        // A vacant slot *in an authenticated path* proves an empty
        // region. An unavailable referenced blob errors in read_region.
        return Ok(None);
    };
    if desc.pages.is_empty() {
        return Ok(None);
    }
    let map = Map::decode(&desc.map).map_err(|_| "bad region map")?;
    let label = usize::from(map.get(name));
    let page = *desc.pages.get(label).ok_or("bad label")?;
    let entries = read_page(cold, page, region, m, guards.as_deref_mut())?;
    let Some((index, (_, ordinal))) = entries.iter().enumerate().find(|(_, (key, _))| key == name)
    else {
        return Ok(None);
    };
    let slot = label
        .checked_mul(SLOTS_PER_PAGE)
        .and_then(|v| v.checked_add(index))
        .ok_or("slot overflow")?;
    if slot >= MAX_REGION_MEMBERS || *ordinal == 0 || *ordinal > root.through {
        return Err("slot bound");
    }
    let cap = read_tape(cold, root, *ordinal, m, guards)?;
    if cap.region as usize != region || cap.slot as usize != slot || cap.scope != name[0] {
        return Err("handle mismatch");
    }
    let old = cap.to_control(*name, *ordinal);
    codec::check_control(&old)?;
    Ok(Some((*ordinal, old)))
}

pub fn lookup_ordinal(
    cold: &Path,
    root: &Root,
    ordinal: u64,
    m: &mut Meter,
    mut guards: Option<&mut Vec<Guard>>,
) -> Result<(Id, base::Capsule)> {
    if ordinal == 0 || ordinal > root.coverage()? {
        return Err("wrong-out");
    }
    if ordinal > root.through {
        let index = (ordinal - root.through - 1) as usize;
        let front = root.front.get(index).ok_or("wrong-out")?;
        let stored = read_tape(cold, root, ordinal, m, guards)?;
        if stored != front.capsule
            || stored.region as usize != base::shard(&front.name)
            || stored.scope != front.name[0]
        {
            return Err("front mismatch");
        }
        return Ok((front.name, stored.to_control(front.name, ordinal)));
    }
    let cap = read_tape(cold, root, ordinal, m, guards.as_deref_mut())?;
    let region = cap.region as usize;
    let slot = cap.slot as usize;
    if region >= codec::SHARDS || slot >= MAX_REGION_MEMBERS {
        return Err("handle bound");
    }
    let page_index = slot / SLOTS_PER_PAGE;
    let in_page = slot % SLOTS_PER_PAGE;
    let Some((_, desc)) = read_region(cold, root, region, m, guards.as_deref_mut())? else {
        return Err("missing-route");
    };
    let page = *desc.pages.get(page_index).ok_or("bad slot")?;
    let entries = read_page(cold, page, region, m, guards)?;
    let (name, stored) = entries.get(in_page).ok_or("missing slot")?;
    if *stored != ordinal || base::shard(name) != region || cap.scope != name[0] {
        return Err("reverse mismatch");
    }
    let map = Map::decode(&desc.map).map_err(|_| "bad region map")?;
    if usize::from(map.get(name)) != page_index {
        return Err("map mismatch");
    }
    let old = cap.to_control(*name, ordinal);
    codec::check_control(&old)?;
    Ok((*name, old))
}
