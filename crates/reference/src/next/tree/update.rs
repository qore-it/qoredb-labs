use super::super::{Blob, Error, Lane, Result};
use super::{
    Link, MAX_CHILDREN, MAX_HEIGHT, MAX_KEY, MAX_ROWS, MAX_VALUE, Node, Pages, Root, Row,
    read_node, retire_pin, stage_node, validate_root,
};
use std::collections::BTreeMap;
use std::ops::Range;

type Input<'a> = &'a [(&'a [u8], &'a [u8])];

fn chunk_ranges(total: usize, max: usize) -> Vec<Range<usize>> {
    if total == 0 {
        return Vec::new();
    }
    let parts = total.div_ceil(max);
    let base = total / parts;
    let rem = total % parts;
    let mut out = Vec::with_capacity(parts);
    let mut start = 0usize;
    for part in 0..parts {
        let len = base + usize::from(part < rem);
        out.push(start..start + len);
        start += len;
    }
    out
}

fn build_level(
    io: &mut impl Pages,
    level: u32,
    children: &[Link],
    mut previous: Option<&Blob>,
) -> Result<Vec<Link>> {
    if level == 0 || level > MAX_HEIGHT {
        return Err(Error::Limit("height"));
    }
    if children.is_empty() {
        return Err(Error::Corrupt("empty level"));
    }
    for child in children {
        if child.pin.lane != Lane::Index {
            return Err(Error::Corrupt("child lane"));
        }
        if child.level != level - 1 {
            return Err(Error::Corrupt("child level"));
        }
    }
    let mut out = Vec::new();
    for range in chunk_ranges(children.len(), MAX_CHILDREN) {
        let group = &children[range];
        if group.len() < 2 || group.len() > MAX_CHILDREN {
            return Err(Error::Corrupt("group size"));
        }
        let mut total = 0u64;
        for child in group {
            total = total
                .checked_add(child.count)
                .ok_or(Error::Limit("count overflow"))?;
        }
        let lo = group[0].lo.clone();
        let hi = group[group.len() - 1].hi.clone();
        let node = Node {
            level,
            count: total,
            lo: lo.clone(),
            hi: hi.clone(),
            rows: Vec::new(),
            children: group.to_vec(),
        };
        let pin = stage_node(io, &node, previous.take())?;
        out.push(Link {
            pin,
            level,
            count: total,
            lo,
            hi,
        });
    }
    Ok(out)
}

fn build_tree(io: &mut impl Pages, updates: Input<'_>) -> Result<Root> {
    if updates.is_empty() {
        return Err(Error::Corrupt("empty build"));
    }
    let mut level = 1u32;
    let mut current = Vec::new();
    for range in chunk_ranges(updates.len(), MAX_ROWS) {
        let group = &updates[range];
        let rows: Vec<Row> = group
            .iter()
            .map(|(key, value)| Row {
                k: key.to_vec(),
                v: value.to_vec(),
            })
            .collect();
        let lo = rows[0].k.clone();
        let hi = rows[rows.len() - 1].k.clone();
        let count = rows.len() as u64;
        let node = Node {
            level: 1,
            count,
            lo: lo.clone(),
            hi: hi.clone(),
            rows,
            children: Vec::new(),
        };
        let pin = stage_node(io, &node, None)?;
        current.push(Link {
            pin,
            level: 1,
            count,
            lo,
            hi,
        });
    }
    while current.len() > 1 {
        level = level.checked_add(1).ok_or(Error::Limit("height"))?;
        if level > MAX_HEIGHT {
            return Err(Error::Limit("height"));
        }
        current = build_level(io, level, &current, None)?;
    }
    let link = current.pop().ok_or(Error::Corrupt("empty tree"))?;
    Ok(Root {
        height: link.level,
        count: link.count,
        top: Some(link.pin),
    })
}

fn update_node(
    io: &mut impl Pages,
    pin: &Blob,
    level: u32,
    count: u64,
    bounds: Option<(&[u8], &[u8])>,
    updates: Input<'_>,
) -> Result<Option<Vec<Link>>> {
    if updates.is_empty() {
        return Ok(None);
    }
    let node = read_node(io, pin)?;
    if node.level != level || node.count != count {
        return Err(Error::Corrupt("node descriptor"));
    }
    if let Some((lo, hi)) = bounds
        && (node.lo.as_slice() != lo || node.hi.as_slice() != hi)
    {
        return Err(Error::Corrupt("child fence"));
    }
    if node.level == 1 {
        let mut merged = Vec::with_capacity(node.rows.len() + updates.len());
        let mut i = 0usize;
        let mut j = 0usize;
        while i < node.rows.len() && j < updates.len() {
            let row = &node.rows[i];
            let (key, value) = updates[j];
            match row.k.as_slice().cmp(key) {
                std::cmp::Ordering::Less => {
                    merged.push(row.clone());
                    i += 1;
                }
                std::cmp::Ordering::Greater => {
                    merged.push(Row {
                        k: key.to_vec(),
                        v: value.to_vec(),
                    });
                    j += 1;
                }
                std::cmp::Ordering::Equal => {
                    merged.push(Row {
                        k: key.to_vec(),
                        v: value.to_vec(),
                    });
                    i += 1;
                    j += 1;
                }
            }
        }
        while i < node.rows.len() {
            merged.push(node.rows[i].clone());
            i += 1;
        }
        while j < updates.len() {
            let (key, value) = updates[j];
            merged.push(Row {
                k: key.to_vec(),
                v: value.to_vec(),
            });
            j += 1;
        }
        if merged == node.rows {
            return Ok(None);
        }
        let mut links = Vec::new();
        let mut previous = Some(pin);
        for range in chunk_ranges(merged.len(), MAX_ROWS) {
            let group = &merged[range];
            let lo = group[0].k.clone();
            let hi = group[group.len() - 1].k.clone();
            let count = group.len() as u64;
            let out = Node {
                level: 1,
                count,
                lo: lo.clone(),
                hi: hi.clone(),
                rows: group.to_vec(),
                children: Vec::new(),
            };
            let blob = stage_node(io, &out, previous.take())?;
            links.push(Link {
                pin: blob,
                level: 1,
                count,
                lo,
                hi,
            });
        }
        retire_pin(io, pin.clone())?;
        return Ok(Some(links));
    }
    let mut combined = Vec::new();
    let mut changed = false;
    let mut start = 0usize;
    let children = &node.children;
    for (index, child) in children.iter().enumerate() {
        let end = if index + 1 < children.len() {
            let sep = children[index + 1].lo.as_slice();
            let offset = updates[start..].partition_point(|(key, _)| *key < sep);
            start + offset
        } else {
            updates.len()
        };
        if start == end {
            combined.push(child.clone());
        } else {
            let next = update_node(
                io,
                &child.pin,
                child.level,
                child.count,
                Some((child.lo.as_slice(), child.hi.as_slice())),
                &updates[start..end],
            )?;
            match next {
                Some(links) => {
                    changed = true;
                    combined.extend(links);
                }
                None => combined.push(child.clone()),
            }
        }
        start = end;
    }
    if start != updates.len() {
        return Err(Error::Corrupt("update routing"));
    }
    if !changed {
        return Ok(None);
    }
    let links = build_level(io, node.level, &combined, Some(pin))?;
    retire_pin(io, pin.clone())?;
    Ok(Some(links))
}

pub(super) fn apply(
    io: &mut impl Pages,
    root: &Root,
    entries: &BTreeMap<Vec<u8>, Vec<u8>>,
) -> Result<Root> {
    if entries.is_empty() {
        return Ok(root.clone());
    }
    let mut updates = Vec::with_capacity(entries.len());
    for (key, value) in entries {
        if key.len() > MAX_KEY {
            return Err(Error::Limit("key"));
        }
        if value.len() > MAX_VALUE {
            return Err(Error::Limit("value"));
        }
        updates.push((key.as_slice(), value.as_slice()));
    }
    validate_root(root)?;
    let Some(top) = root.top.as_ref() else {
        return build_tree(io, &updates);
    };
    let changed = update_node(io, top, root.height, root.count, None, &updates)?;
    let Some(mut current) = changed else {
        return Ok(root.clone());
    };
    let mut level = root.height;
    while current.len() > 1 {
        level = level.checked_add(1).ok_or(Error::Limit("height"))?;
        if level > MAX_HEIGHT {
            return Err(Error::Limit("height"));
        }
        current = build_level(io, level, &current, None)?;
    }
    let link = current.pop().ok_or(Error::Corrupt("empty tree"))?;
    Ok(Root {
        height: link.level,
        count: link.count,
        top: Some(link.pin),
    })
}
