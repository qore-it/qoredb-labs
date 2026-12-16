//! Reconstruct a headerless slot layout from the verified individual-file control.
use super::*;
use crate::check_store::tier_code;
use qoredb_goals::GoalError;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Group {
    pub first: usize,
    pub count: usize,
    pub name: String,
    pub lengths: [u64; 8],
}

pub(crate) fn originals(inv: &Inventory) -> Vec<(String, u64)> {
    inv.objects
        .iter()
        .map(|(name, end)| (name.clone(), inv.sizes[*end as usize - 1].1))
        .collect()
}

pub(crate) fn groups(inv: &Inventory) -> Result<Vec<Group>> {
    plan(&originals(inv), &inv.code_slots, &inv.extent_counts)
}

pub(crate) fn counts(lengths: &[u64], backlog: usize, width: usize) -> Vec<usize> {
    let mut spans = Vec::new();
    for chunk in lengths.chunks(backlog) {
        let mut bytes = 0;
        let mut count = 0;
        for &size in chunk {
            if count == width || (count > 0 && bytes + size > 8 * 1024 * 1024) {
                spans.push(count);
                bytes = 0;
                count = 0;
            }
            count += 1;
            bytes += size;
        }
        if count > 0 {
            spans.push(count);
        }
    }
    spans
}

pub(crate) fn boundaries(inv: &Inventory, page: usize) -> Result<Vec<usize>> {
    let mut ends = Vec::new();
    let mut total = 0;
    let mut count = 0;
    let units = if inv.extent_counts.is_empty() {
        vec![1; inv.objects.len()]
    } else {
        inv.extent_counts.clone()
    };
    for n in units {
        ensure(n <= page && n > 0, "offline page splits an extent")?;
        if count + n > page {
            ends.push(total);
            count = 0;
        }
        count += n;
        total += n;
    }
    ends.push(total);
    Ok(ends)
}

pub(crate) fn units(inv: &Inventory) -> Vec<usize> {
    if inv.extent_counts.is_empty() {
        return (0..inv.objects.len()).collect();
    }
    inv.extent_counts
        .iter()
        .enumerate()
        .flat_map(|(i, n)| std::iter::repeat_n(i, *n))
        .collect()
}

pub(crate) fn roles_for(
    objects: &[(String, u64)],
    mode: &str,
    widths: &[u8],
) -> Result<Vec<[usize; 4]>> {
    let masked = matches!(mode, "window" | "online");
    let plan = if masked {
        Some(window::replay(
            mode,
            &objects.iter().map(|o| o.1).collect::<Vec<_>>(),
            widths,
        )?)
    } else {
        ensure(widths.is_empty(), "unexpected extent horizon")?;
        None
    };
    let mut loads = placed::Loads::default();
    objects
        .iter()
        .enumerate()
        .map(|(i, (name, n))| {
            if let Some(plan) = &plan {
                window::roles(name, plan.masks[i])
            } else {
                loads.place(mode, name, *n)
            }
        })
        .collect()
}

pub(crate) fn plan(
    objects: &[(String, u64)],
    roles: &[[usize; 4]],
    counts: &[usize],
) -> Result<Vec<Group>> {
    ensure(
        !counts.is_empty()
            && counts.len() <= objects.len()
            && roles.len() == objects.len()
            && objects.len() <= 4096
            && counts.iter().all(|&n| (1..=256).contains(&n))
            && counts.iter().sum::<usize>() == objects.len(),
        "invalid extent counts",
    )?;
    let mut first = 0;
    let mut groups = Vec::new();
    for &count in counts {
        let mut lengths = [0; 8];
        let mut total = 0;
        let mut material = b"QoreDB/extent/v1".to_vec();
        for i in first..first + count {
            let (name, n) = &objects[i];
            let hex = name
                .strip_suffix(".qpk")
                .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or_else(|| GoalError::Invalid("malformed control range name".into()))?;
            ensure((1..=LIMIT).contains(n), "unbounded extent object")?;
            total += n;
            for pair in hex.as_bytes().as_chunks::<2>().0 {
                material.push(
                    u8::from_str_radix(std::str::from_utf8(pair).expect("hex"), 16)
                        .expect("hex byte"),
                );
            }
            for slot in roles[i] {
                ensure(slot < 8, "unassigned extent slot")?;
                material.push(slot as u8);
                lengths[slot] += n.div_ceil(2);
            }
        }
        ensure(
            count == 1 || total <= 8 * 1024 * 1024,
            "oversized aggregate",
        )?;
        groups.push(Group {
            first,
            count,
            name: format!("{}.qex", sha256_hex(&material)),
            lengths,
        });
        first += count;
    }
    Ok(groups)
}

pub(crate) fn inspect_extents(
    root: &Path,
    id: StoreId,
    head: usize,
    mode: &str,
    widths: &[u8],
    counts: &[usize],
    objects: &[(String, u64)],
) -> Result<Inventory> {
    ensure(
        objects.len() <= head && objects.len() <= 4096 && root.symlink_metadata()?.is_dir(),
        "invalid extent root or coverage",
    )?;
    let roles = roles_for(objects, mode, widths)?;
    let groups = plan(objects, &roles, counts)?;
    let mut ranges = Vec::new();
    let mut allocated = 0;
    let mut seen = BTreeSet::new();
    let mut slots = BTreeSet::new();
    for i in 0..8 {
        let path = root.join(format!("slot-{i}"));
        let meta = path.symlink_metadata()?;
        ensure(
            meta.is_dir() && slots.insert((meta.dev(), meta.ino())),
            "invalid extent directory",
        )?;
        let mut want = groups
            .iter()
            .filter(|g| g.lengths[i] > 0)
            .map(|g| g.name.as_str())
            .collect::<BTreeSet<_>>();
        for file in fs::read_dir(path)? {
            let file = file?;
            let meta = file.path().symlink_metadata()?;
            ensure(
                meta.is_file()
                    && meta.nlink() == 1
                    && meta.len() <= LIMIT
                    && seen.insert((meta.dev(), meta.ino()))
                    && file
                        .file_name()
                        .to_str()
                        .is_some_and(|name| want.remove(name)),
                "unexpected, linked or misplaced extent file",
            )?;
            allocated += meta.blocks() * 512;
        }
        ensure(want.is_empty(), "missing assigned extent file")?;
    }
    for g in groups {
        let mut raw = [const { Vec::new() }; 8];
        let mut at = [0usize; 8];
        for (i, bytes) in raw.iter_mut().enumerate() {
            if g.lengths[i] == 0 {
                continue;
            }
            let path = root.join(format!("slot-{i}")).join(&g.name);
            fs::File::open(path)?
                .take(g.lengths[i] + 1)
                .read_to_end(bytes)?;
            ensure(
                bytes.len() as u64 == g.lengths[i],
                "incorrect extent file length",
            )?;
        }
        for i in g.first..g.first + g.count {
            let (name, len) = &objects[i];
            let h = len.div_ceil(2) as usize;
            let pieces = roles[i].map(|slot| {
                let start = at[slot];
                at[slot] += h;
                &raw[slot][start..start + h]
            });
            let mut data = pieces[0]
                .iter()
                .zip(pieces[1])
                .flat_map(|(&a, &b)| [a, b])
                .collect::<Vec<_>>();
            if len % 2 != 0 {
                ensure(data.pop() == Some(0), "noncanonical extent padding")?;
            }
            let range = parse(&data, id)?;
            ensure(
                range.ordinal == i as u64 + 1
                    && format!("{}.qpk", range.digest) == *name
                    && tier_code::encode(&data)
                        .iter()
                        .zip(pieces)
                        .all(|(a, b)| a == b),
                "extent contains the wrong object, order or parity",
            )?;
            ranges.push(range);
        }
        ensure(at.map(|v| v as u64) == g.lengths, "unclaimed extent bytes")?;
    }
    let mut inv = assemble(ranges, allocated, head)?;
    inv.code_mode = Some(mode.to_owned());
    inv.code_slots = roles;
    inv.widths = widths.to_vec();
    inv.extent_counts = counts.to_vec();
    Ok(inv)
}
