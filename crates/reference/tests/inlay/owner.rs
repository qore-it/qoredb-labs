//! Owner-local slice updates, prefix split grouping and shared output packing.
use crate::codec as shoal;
use crate::disk::{self, Meter};
use crate::model::{Legacy, Manifest, Owner, Slice};
use crate::wire::{self, Entry, MAX_OWNER, Page, Result, SLOTS};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::Write;
use std::path::Path;
pub struct Out {
    pub owner: usize,
    pub slice: usize,
    pub entries: Vec<Entry>,
}
pub fn check_capacity(old_total: usize, pending: usize) -> Result<()> {
    need!(
        old_total
            .checked_add(pending)
            .is_some_and(|n| n <= MAX_OWNER),
        "full"
    );
    Ok(())
}
pub fn read_slice(
    manifest: &Manifest,
    dir: &Path,
    owner: &Owner,
    index: usize,
    withheld: &BTreeSet<u64>,
    meter: &mut Meter,
) -> Result<Vec<Entry>> {
    let slice = owner.slices.get(index).ok_or("slice")?;
    let page = disk::read_page(dir, manifest, slice.page, withheld, meter)?;
    let start = usize::from(slice.offset);
    let entries = page
        .entries
        .get(start..start + usize::from(slice.len))
        .ok_or("slice range")?
        .to_vec();
    meter.owner_slots_read += entries.len() as u64;
    Ok(entries)
}
fn placeholder(len: usize) -> Slice {
    Slice {
        page: 0,
        offset: 0,
        len: len as u8,
        used: 0,
        digest: [0; 32],
    }
}
fn partition(entries: &[Entry]) -> Result<Vec<usize>> {
    need!(
        !entries.is_empty() && entries.len() <= MAX_OWNER,
        "owner full"
    );
    if entries.len() <= SLOTS {
        Ok(vec![entries.len()])
    } else {
        Ok(vec![SLOTS, entries.len() - SLOTS])
    }
}
fn build(entries: &[Entry], outs: &mut Vec<(usize, Vec<Entry>)>) -> Result<Vec<Slice>> {
    let mut slices = Vec::new();
    let mut at = 0;
    for len in partition(entries)? {
        let index = slices.len();
        slices.push(placeholder(len));
        outs.push((index, entries[at..at + len].to_vec()));
        at += len;
    }
    Ok(slices)
}
type OwnerOutputs = Vec<(usize, Vec<Entry>)>;
pub fn plan_owner(
    manifest: &Manifest,
    dir: &Path,
    existing: Option<&Owner>,
    (width, prefix): (u8, u64),
    caps: &[shoal::Capsule],
    withheld: &BTreeSet<u64>,
    meter: &mut Meter,
) -> Result<(Owner, OwnerOutputs)> {
    let mut fresh = Vec::with_capacity(caps.len());
    for capsule in caps {
        let y = u128::from_be_bytes(wire::permute(&capsule.name));
        fresh.push(Entry {
            rem: wire::remainder(y, width)?,
            ordinal: capsule.position,
        });
    }
    check_capacity(existing.map_or(0, |o| o.total()), fresh.len())?;
    need!(!existing.is_some_and(|o| o.legacy.is_some()), "stale owner");
    let (outs, slices) = match existing.map_or(0, |o| o.slices.len()) {
        0 => {
            meter.owner_new += 1;
            let mut outs = Vec::new();
            let slices = build(&fresh, &mut outs)?;
            (outs, slices)
        }
        1 => {
            meter.owner_one_kept += 1;
            let first = existing.unwrap().slices[0].clone();
            let len = fresh.len();
            (vec![(1, fresh)], vec![first, placeholder(len)])
        }
        2 => {
            let owner = existing.unwrap();
            if usize::from(owner.slices[1].len) + fresh.len() <= SLOTS {
                meter.owner_second_rewritten += 1;
                let mut second = read_slice(manifest, dir, owner, 1, withheld, meter)?;
                second.extend_from_slice(&fresh);
                let len = second.len() as u8;
                (
                    vec![(1, second)],
                    vec![owner.slices[0].clone(), placeholder(usize::from(len))],
                )
            } else {
                meter.owner_repartitioned += 1;
                let mut all = read_slice(manifest, dir, owner, 0, withheld, meter)?;
                all.extend(read_slice(manifest, dir, owner, 1, withheld, meter)?);
                all.extend_from_slice(&fresh);
                let mut outs = Vec::new();
                let slices = build(&all, &mut outs)?;
                (outs, slices)
            }
        }
        _ => return Err("slice count"),
    };
    let owner = Owner {
        width,
        prefix,
        slices,
        legacy: None,
    };
    Ok((owner, outs))
}
pub fn pack_and_seal(
    dir: &Path,
    shared: bool,
    outs: &mut [Out],
    owners: &mut [Owner],
    meter: &mut Meter,
) -> Result<u64> {
    let mut packs: Vec<Vec<Entry>> = Vec::new();
    let mut assign = vec![(0usize, 0usize); outs.len()];
    for (index, out) in outs.iter().enumerate() {
        let len = out.entries.len();
        need!((1..=SLOTS).contains(&len), "slice shape");
        let page = if shared {
            packs.iter().position(|p| p.len() + len <= SLOTS)
        } else {
            None
        };
        let page = page.unwrap_or_else(|| {
            packs.push(Vec::new());
            packs.len() - 1
        });
        assign[index] = (page, packs[page].len());
        packs[page].extend_from_slice(&out.entries);
    }
    let count = packs.len() as u64;
    let first = disk::reserve(dir, count, meter)?;
    for (page_index, entries) in packs.into_iter().enumerate() {
        let ordinal = first + page_index as u64;
        let used = entries.len() as u8;
        let raw = Page { ordinal, entries }.encode()?;
        let digest = disk::sha(&raw);
        let mut file =
            File::create_new(disk::page_path(dir, ordinal)).map_err(|_| "page exists")?;
        file.write_all(&raw)
            .and_then(|_| file.sync_all())
            .map_err(|_| "page write")?;
        meter.page_writes += 1;
        meter.page_write_bytes += raw.len() as u64;
        meter.page_seals += 1;
        for (index, &(at, offset)) in assign.iter().enumerate() {
            if at == page_index {
                let out = &outs[index];
                let slice = &mut owners[out.owner].slices[out.slice];
                slice.page = ordinal;
                slice.offset = offset as u8;
                slice.len = out.entries.len() as u8;
                slice.used = used;
                slice.digest = digest;
            }
        }
    }
    File::open(dir.join("pages"))
        .and_then(|d| d.sync_all())
        .map_err(|_| "pages sync")?;
    Ok(count)
}
pub fn split_owners(
    manifest: &Manifest,
    dir: &Path,
    withheld: &BTreeSet<u64>,
    meter: &mut Meter,
) -> Result<(Vec<Owner>, Vec<Out>)> {
    let mut owners = Vec::new();
    let mut children: BTreeMap<u64, Vec<Entry>> = BTreeMap::new();
    for old in manifest.owners.iter().filter(|o| !o.slices.is_empty()) {
        need!(old.width == 32 && old.legacy.is_none(), "owner phase");
        let mut entries = Vec::new();
        for index in 0..old.slices.len() {
            entries.extend(read_slice(manifest, dir, old, index, withheld, meter)?);
        }
        let mut child_ids = Vec::with_capacity(entries.len());
        for entry in entries {
            let y = wire::full(old.prefix, 32, &entry.rem)?;
            let child = wire::child(y);
            let q = wire::prefix(y, 37)?;
            need!(q == ((old.prefix << 5) | u64::from(child)), "split prefix");
            child_ids.push(child);
            children.entry(q).or_default().push(Entry {
                rem: wire::remainder(y, 37)?,
                ordinal: entry.ordinal,
            });
        }
        owners.push(Owner {
            width: 32,
            prefix: old.prefix,
            slices: Vec::new(),
            legacy: Some(Legacy::new(old.prefix as u32, &child_ids)?),
        });
    }
    let mut outs = Vec::new();
    for (prefix, entries) in children {
        let owner = owners.len();
        let mut chunks = Vec::new();
        let slices = build(&entries, &mut chunks)?;
        for (slice, entries) in chunks {
            outs.push(Out {
                owner,
                slice,
                entries,
            });
        }
        owners.push(Owner {
            width: 37,
            prefix,
            slices,
            legacy: None,
        });
    }
    Ok((owners, outs))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn full_owner_refuses_ninth_unresolved_or_extra_slot() {
        assert_eq!(check_capacity(55, 1), Ok(()));
        assert_eq!(check_capacity(56, 1), Err("full"));
        assert_eq!(check_capacity(usize::MAX, 1), Err("full"));
        assert_eq!(wire::admit_positions(0, 1, 8), Err("ninth"));
    }
}
