//! Independent full audit, checked local transition and ordered append.
use super::codec::{CAPSULE, Capsule, FRONT, PAGE, Page, SECTOR};
use super::root::{Meter, Result, Root, digest, page_path, seals};
use crate::map::Map;
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::unix::fs::FileExt;
use std::path::Path;

pub fn validate_files(root: &Root, cold: &Path, ordered: &[Capsule], m: &mut Meter) -> Result<()> {
    let coverage = root.coverage()?;
    if root.capsule_len != coverage.checked_mul(CAPSULE as u64).ok_or("capsule wrap")?
        || ordered.len() as u64 != coverage
    {
        return Err("root cut");
    }
    if ordered
        .iter()
        .enumerate()
        .any(|(i, c)| c.position != i as u64 + 1)
    {
        return Err("unordered input");
    }
    if root.front.len() > FRONT || !root.front.iter().eq(&ordered[root.through as usize..]) {
        return Err("wrong front");
    }
    let path = cold.join("capsules.bin");
    if fs::metadata(&path).map_err(|_| "miss-caps")?.len() < root.capsule_len {
        return Err("trunc-caps");
    }
    let len = usize::try_from(root.capsule_len).map_err(|_| "capsule size")?;
    let mut bytes = vec![0u8; len];
    File::open(&path)
        .and_then(|mut f| f.read_exact(&mut bytes))
        .map_err(|_| "trunc-caps")?;
    m.verify_read += len as u64;
    if seals(&bytes) != root.seals {
        return Err("bad capsule seal");
    }
    for (i, chunk) in bytes.as_chunks::<CAPSULE>().0.iter().enumerate() {
        if Capsule::decode(chunk)? != ordered[i] {
            return Err("wrong-caps");
        }
    }
    let (mut positions, mut names) = (BTreeSet::new(), BTreeSet::new());
    for (si, s) in root.shards.iter().enumerate() {
        if s.pages.is_empty() {
            if !s.map.is_empty() {
                return Err("empty map bytes");
            }
            continue;
        }
        let map = Map::decode(&s.map).map_err(|_| "bad map")?;
        if map.runs() as usize != s.pages.len() {
            return Err("wrong map runs");
        }
        for (pi, d) in s.pages.iter().enumerate() {
            let raw = fs::read(page_path(cold, si, d.page)).map_err(|_| "miss-page")?;
            if raw.len() != PAGE {
                return Err("page length");
            }
            m.page_read_sectors += 1;
            if digest(&raw) != d.digest {
                return Err("bad-seal");
            }
            let page = Page::decode(raw.as_slice().try_into().unwrap())?;
            if usize::from(page.shard) != si {
                return Err("wrong shard");
            }
            for (name, ordinal) in page.entries {
                let index = usize::try_from(ordinal.checked_sub(1).ok_or("zero ordinal")?)
                    .map_err(|_| "ordinal span")?;
                let Some(c) = ordered.get(index).filter(|_| ordinal <= root.through) else {
                    return Err("stray member");
                };
                if c.name != name {
                    return Err("omitted");
                }
                if !positions.insert(ordinal) || !names.insert(name) || map.get(&name) != pi as u8 {
                    return Err("dup or wrong label");
                }
            }
        }
    }
    if positions.len() != root.through as usize
        || names.len() != root.through as usize
        || positions.iter().copied().ne(1..=root.through)
    {
        return Err("omitted");
    }
    Ok(())
}

fn cap_offset(ordinal: u64) -> Result<u64> {
    ordinal
        .checked_sub(1)
        .and_then(|n| n.checked_mul(CAPSULE as u64))
        .and_then(|n| n.checked_add(CAPSULE as u64))
        .ok_or("ord-wrap")
}

pub fn append_checked(
    cold: &Path,
    root: &Root,
    next: &mut Root,
    c: &Capsule,
    m: &mut Meter,
) -> Result<()> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(cold.join("capsules.bin"))
        .map_err(|_| "miss-caps")?;
    let extent = file.metadata().map_err(|_| "miss-caps")?.len();
    let end = cap_offset(c.position)?;
    if extent < root.capsule_len
        || end
            != root
                .capsule_len
                .checked_add(CAPSULE as u64)
                .ok_or("ord-wrap")?
    {
        return Err("capsule gap");
    }
    let start = root.capsule_len / SECTOR as u64 * SECTOR as u64;
    let tail = (root.capsule_len - start) as usize;
    let mut want = vec![0u8; tail];
    if tail != 0 {
        file.read_exact_at(&mut want, start)
            .map_err(|_| "trunc-caps")?;
        m.update_read += tail as u64;
        if next.seals.pop() != Some(digest(&want)) {
            return Err("stale capsule seal");
        }
    }
    want.extend_from_slice(&c.encode());
    file.write_all_at(&want[tail..], root.capsule_len)
        .map_err(|_| "capsule write")?;
    file.set_len(end).map_err(|_| "capsule trim")?;
    file.sync_all().map_err(|_| "capsule sync")?;
    m.capsule_write += CAPSULE as u64;
    m.capsule_write_calls += 1;
    let mut got = vec![0u8; want.len()];
    file.read_exact_at(&mut got, start)
        .map_err(|_| "trunc-caps")?;
    m.verify_read += got.len() as u64;
    if got != want {
        return Err("wrong-caps");
    }
    next.seals.extend(seals(&got));
    next.capsule_len = end;
    Ok(())
}

pub fn check_transition(before: &Root, after: &Root) -> Result<()> {
    if before.ids != after.ids
        || after.through < before.through
        || after.capsule_len < before.capsule_len
        || after.coverage()? < before.coverage()?
        || after.front.len() > FRONT
    {
        return Err("wrong predecessor");
    }
    for (old, new) in before.shards.iter().zip(&after.shards) {
        if old == new {
            continue;
        }
        if !old.pages.is_empty() {
            if new.pages.len() < old.pages.len() {
                return Err("lost page");
            }
            if new.pages[..old.pages.len() - 1] != old.pages[..old.pages.len() - 1] {
                return Err("off-path change");
            }
            if new.pages == old.pages && new.map != old.map {
                return Err("off-path map");
            }
        }
    }
    Ok(())
}

// Inductive check: the old binding is selected. For each changed
// shard reconstruct its entire expected membership from that shard
// alone and the bounded front, not from the test's ordered history.
pub fn validate_flush(before: &Root, after: &Root, cold: &Path, m: &mut Meter) -> Result<()> {
    use super::codec::{SLOTS, shard};
    check_transition(before, after)?;
    if after.shards.len() != before.shards.len()
        || !after.front.is_empty()
        || after.through != before.coverage()?
        || after.seals != before.seals
        || after.capsule_len != before.capsule_len
    {
        return Err("flush boundary");
    }
    for (si, (old, new)) in before.shards.iter().zip(&after.shards).enumerate() {
        let additions = before
            .front
            .iter()
            .filter(|c| shard(&c.name) == si)
            .map(|c| (c.name, c.position))
            .collect::<Vec<_>>();
        if additions.is_empty() {
            if old != new {
                return Err("untouched shard");
            }
            continue;
        }
        let mut read = |desc: &super::root::PageDesc| -> Result<Page> {
            let raw = fs::read(page_path(cold, si, desc.page)).map_err(|_| "miss-page")?;
            m.flush_verify_bytes += raw.len() as u64;
            if digest(&raw) != desc.digest {
                return Err("bad-seal");
            }
            let p = Page::decode(raw.as_slice().try_into().map_err(|_| "page length")?)?;
            if usize::from(p.shard) != si {
                return Err("wrong shard");
            }
            Ok(p)
        };
        let mut expected = vec![];
        for d in &old.pages {
            expected.extend(read(d)?.entries);
        }
        expected.extend(additions);
        let labels = Map::decode(&new.map).map_err(|_| "bad map")?;
        if new.pages.len() != expected.len().div_ceil(SLOTS)
            || usize::from(labels.runs()) != new.pages.len()
        {
            return Err("wrong page count");
        }
        for (i, (d, entries)) in new.pages.iter().zip(expected.chunks(SLOTS)).enumerate() {
            if read(d)?.entries != entries {
                return Err("membership changed");
            }
            for (name, _) in entries {
                if shard(name) != si || usize::from(labels.get(name)) != i {
                    return Err("wrong label");
                }
            }
        }
    }
    Ok(())
}
