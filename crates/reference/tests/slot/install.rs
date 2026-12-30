//! Cold staging and ordered-input validation for the slot file trial.
use super::codec::{CAPSULE, Capsule, Id, LEAF, Leaf, MAX_ENTRIES, SECTOR};
use super::files::{CAPSULES, DIRECTORY, read_verify_page};
use super::root::{
    LeafDesc, Meter, Result, Root, capsule_offset, digest, seals, write_capsule_raw,
};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::FileExt;
use std::path::Path;

pub fn validate_files(
    root: &Root,
    directory: &Path,
    capsules: &Path,
    ordered: &[Capsule],
    meter: &mut Meter,
) -> Result<()> {
    if !root.tail.is_empty()
        || root.through != ordered.len() as u64
        || root.capsule_len != ordered.len() as u64 * CAPSULE as u64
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
    let cap_meta = fs::metadata(capsules).map_err(|_| "miss-caps")?;
    if cap_meta.len() < root.capsule_len {
        return Err("trunc-caps");
    }
    if cap_meta.len() != root.capsule_len {
        return Err("extra-caps");
    }
    let cap_bytes = fs::read(capsules).map_err(|_| "miss-caps")?;
    meter.verify_read += cap_bytes.len() as u64;
    if seals(&cap_bytes) != root.seals {
        return Err("bad capsule seal");
    }
    for (i, chunk) in cap_bytes.as_chunks::<CAPSULE>().0.iter().enumerate() {
        if Capsule::decode(chunk)? != ordered[i] {
            return Err("wrong-caps");
        }
    }
    let directory_file = File::open(directory).map_err(|_| "miss-leaf")?;
    let directory_meta = directory_file.metadata().map_err(|_| "miss-leaf")?;
    let (mut positions, mut names) = (BTreeSet::new(), BTreeSet::new());
    let mut last = None;
    for desc in &root.leaves {
        let page = read_verify_page(&directory_file, directory_meta.len(), desc.page, meter)?;
        if digest(&page) != desc.digest {
            return Err("bad-seal");
        }
        let leaf = Leaf::decode(&page)?;
        if leaf.scope != desc.scope || leaf.entries.first().map(|entry| entry.0) != Some(desc.low) {
            return Err("bad-route");
        }
        for (name, ordinal) in leaf.entries {
            // Correct members in overlapping ranges can still be missed
            // by the low-key lookup, even with valid per-page seals.
            ensure!(last.is_none_or(|key| key < (desc.scope, name)), "overlap");
            last = Some((desc.scope, name));
            let index = usize::try_from(ordinal.checked_sub(1).ok_or("zero ordinal")?)
                .map_err(|_| "ordinal span")?;
            let Some(capsule) = ordered.get(index) else {
                return Err("stray member");
            };
            if capsule.scope != desc.scope || capsule.name != name {
                return Err("omitted");
            }
            if !positions.insert(ordinal) || !names.insert((desc.scope, name)) {
                return Err("dup-member");
            }
        }
    }
    if positions.len() != ordered.len() || names.len() != ordered.len() {
        return Err("omitted");
    }
    Ok(())
}

pub fn stage_cold(
    cold: &Path,
    ids: [[u8; 16]; 2],
    ordered: &[Capsule],
    meter: &mut Meter,
) -> Result<Root> {
    let (directory_stage, capsules_stage) =
        (cold.join("directory.stage"), cold.join("capsules.stage"));
    let mut caps = File::create_new(&capsules_stage).map_err(|_| "stage exists")?;
    let dir = File::create_new(&directory_stage).map_err(|_| "stage exists")?;
    let mut capsule_bytes = Vec::with_capacity(ordered.len() * CAPSULE);
    for capsule in ordered {
        let raw = capsule.encode();
        caps.write_all(&raw).map_err(|_| "capsule write")?;
        capsule_bytes.extend_from_slice(&raw);
        meter.capsule_write += CAPSULE as u64;
        meter.capsule_write_calls += 1;
    }
    caps.sync_all().map_err(|_| "capsule sync")?;
    let (mut leaves, mut page) = (Vec::new(), 0u64);
    for scope in [1u8, 2u8] {
        let mut entries: Vec<(Id, u64)> = ordered
            .iter()
            .filter(|capsule| capsule.scope == scope)
            .map(|capsule| (capsule.name, capsule.position))
            .collect();
        entries.sort_by_key(|entry| entry.0);
        let mut chunks = Vec::new();
        let mut end = entries.len();
        while end != 0 {
            let start = end.saturating_sub(MAX_ENTRIES);
            chunks.push(entries[start..end].to_vec());
            end = start;
        }
        chunks.reverse();
        for chunk in chunks {
            let leaf = Leaf::new(scope, chunk)?;
            let raw = leaf.encode()?;
            dir.write_all_at(&raw, page * SECTOR as u64)
                .map_err(|_| "leaf write")?;
            meter.leaf_write += LEAF as u64;
            meter.leaf_write_pages += 1;
            meter.leaf_write_calls += 1;
            leaves.push(LeafDesc {
                scope,
                low: leaf.entries[0].0,
                page,
                digest: digest(&raw),
            });
            page += 1;
        }
    }
    dir.sync_all().map_err(|_| "leaf sync")?;
    let root = Root {
        ids,
        through: ordered.len() as u64,
        leaves,
        capsule_len: capsule_bytes.len() as u64,
        seals: seals(&capsule_bytes),
        tail: Vec::new(),
    };
    validate_files(&root, &directory_stage, &capsules_stage, ordered, meter)?;
    drop((caps, dir));
    fs::rename(&directory_stage, cold.join(DIRECTORY)).map_err(|_| "publish directory")?;
    fs::rename(&capsules_stage, cold.join(CAPSULES)).map_err(|_| "publish capsules")?;
    File::open(cold)
        .and_then(|dir| dir.sync_all())
        .map_err(|_| "dir sync")?;
    Ok(root)
}

// Check the partial sector against its old seal before extending it.
// The earlier sectors are still addressed by the same selected seals.
pub fn append_checked(
    cold: &Path,
    root: &Root,
    next: &mut Root,
    capsule: &Capsule,
    meter: &mut Meter,
) -> Result<()> {
    let path = cold.join(CAPSULES);
    let extent = fs::metadata(&path).map_err(|_| "miss-caps")?.len();
    ensure!(
        extent == root.capsule_len && capsule_offset(capsule.position)? == extent,
        "capsule gap"
    );
    let at = extent / SECTOR as u64 * SECTOR as u64;
    let tail = (extent - at) as usize;
    let mut expected = vec![0; tail];
    if tail != 0 {
        File::open(&path)
            .and_then(|f| f.read_exact_at(&mut expected, at))
            .map_err(|_| "trunc-caps")?;
        meter.update_read += tail as u64;
        ensure!(
            next.seals.pop() == Some(digest(&expected)),
            "stale capsule seal"
        );
    }
    let raw = capsule.encode();
    expected.extend_from_slice(&raw);
    write_capsule_raw(cold, extent, &raw, meter)?;
    let mut got = vec![0; expected.len()];
    File::open(path)
        .and_then(|f| f.read_exact_at(&mut got, at))
        .map_err(|_| "trunc-caps")?;
    meter.verify_read += got.len() as u64;
    ensure!(got == expected, "wrong-caps");
    next.seals.extend(seals(&got));
    next.capsule_len = extent.checked_add(CAPSULE as u64).ok_or("ord-wrap")?;
    Ok(())
}

// Allow exactly one old leaf to change. Verify the whole replacement
// interval against its predecessor and optional ordered append.
pub fn check_replacement(
    cold: &Path,
    old: &Root,
    after: &Root,
    at: usize,
    new: Option<&Capsule>,
    meter: &mut Meter,
) -> Result<()> {
    let file = File::open(cold.join(DIRECTORY)).map_err(|_| "miss-leaf")?;
    let len = file.metadata().map_err(|_| "miss-leaf")?.len();
    let mut read = |d: &LeafDesc| -> Result<Leaf> {
        let bytes = read_verify_page(&file, len, d.page, meter)?;
        ensure!(digest(&bytes) == d.digest, "bad-seal");
        let leaf = Leaf::decode(&bytes)?;
        ensure!(
            leaf.scope == d.scope && leaf.entries.first().map(|x| x.0) == Some(d.low),
            "bad-route"
        );
        Ok(leaf)
    };
    let desc = old.leaves.get(at).ok_or("missing predecessor")?;
    let mut expected = read(desc)?.entries;
    if let Some(c) = new {
        ensure!(c.scope == desc.scope, "wrong scope");
        let j = expected
            .binary_search_by_key(&c.name, |x| x.0)
            .err()
            .ok_or("dup-member")?;
        expected.insert(j, (c.name, c.position));
    }
    let count = after
        .leaves
        .len()
        .checked_sub(old.leaves.len())
        .ok_or("lost leaf")?
        + 1;
    ensure!(count <= 2, "split count");
    let changes = &after.leaves[at..at + count];
    ensure!(
        old.replace_leaf(at, changes.to_vec())? == *after,
        "off-path change"
    );
    let mut got = vec![];
    for d in changes {
        ensure!(d.scope == desc.scope, "wrong scope");
        got.extend(read(d)?.entries);
    }
    ensure!(got == expected, "split coverage");
    Ok(())
}
