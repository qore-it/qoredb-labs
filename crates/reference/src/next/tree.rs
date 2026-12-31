//! Copy-on-write B+ tree over immutable index pages.
//!
//! Leaves hold sorted key/value rows, bounded to [`MAX_ROWS`] entries.
//! Internal nodes hold ordered child links with fences and subtree counts,
//! bounded to [`MAX_CHILDREN`] links. A [`Root`] descriptor contains only
//! height, total count and the top page pin; it never inlines the tree.
//! All changed old pages are retired once, only final replacement pages are
//! staged, and untouched child pins are carried forward unchanged.

use super::Lane;
use super::{Blob, Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(super) trait Pages {
    fn read(&mut self, pin: &Blob) -> Result<Vec<u8>>;
    fn compact(&self) -> bool {
        false
    }
    fn stage(&mut self, raw: Vec<u8>, previous: Option<&Blob>) -> Result<Blob>;
    fn retire(&mut self, pin: Blob) -> Result<()>;
}

const MAX_KEY: usize = 2048;
const MAX_VALUE: usize = 2048;
const MAX_ROWS: usize = 16;
const MAX_CHILDREN: usize = 16;
const MAX_PAGE: usize = 2 * 1024 * 1024;
const MAX_HEIGHT: u32 = 64;

/// One key/value pair, ordered by key.
pub(super) type Pair = (Vec<u8>, Vec<u8>);

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Root {
    height: u32,
    count: u64,
    #[serde(default)]
    top: Option<Blob>,
}

impl Root {
    pub(super) fn height(&self) -> u32 {
        self.height
    }

    pub(super) fn count(&self) -> u64 {
        self.count
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    k: Vec<u8>,
    v: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    pin: Blob,
    level: u32,
    count: u64,
    lo: Vec<u8>,
    hi: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    level: u32,
    count: u64,
    lo: Vec<u8>,
    hi: Vec<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    rows: Vec<Row>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    children: Vec<Link>,
}

fn validate_node(node: &Node) -> Result<()> {
    if node.level == 0 || node.level > MAX_HEIGHT {
        return Err(Error::Corrupt("node level"));
    }
    if node.lo.len() > MAX_KEY || node.hi.len() > MAX_KEY {
        return Err(Error::Corrupt("node bounds"));
    }
    if node.lo.as_slice() > node.hi.as_slice() {
        return Err(Error::Corrupt("node bounds order"));
    }
    let min = 1u64
        .checked_shl(node.level - 1)
        .ok_or(Error::Corrupt("node level"))?;
    if node.count < min {
        return Err(Error::Corrupt("node count"));
    }
    if node.level == 1 {
        if !node.children.is_empty() {
            return Err(Error::Corrupt("leaf children"));
        }
        if node.rows.is_empty() || node.rows.len() > MAX_ROWS {
            return Err(Error::Corrupt("leaf rows"));
        }
        if node.count != node.rows.len() as u64 {
            return Err(Error::Corrupt("leaf count"));
        }
        for (index, row) in node.rows.iter().enumerate() {
            if row.k.len() > MAX_KEY {
                return Err(Error::Corrupt("leaf key"));
            }
            if row.v.len() > MAX_VALUE {
                return Err(Error::Corrupt("leaf value"));
            }
            if index > 0 && row.k.as_slice() <= node.rows[index - 1].k.as_slice() {
                return Err(Error::Corrupt("leaf order"));
            }
        }
        if node.rows[0].k.as_slice() != node.lo.as_slice()
            || node.rows[node.rows.len() - 1].k.as_slice() != node.hi.as_slice()
        {
            return Err(Error::Corrupt("leaf bounds"));
        }
        return Ok(());
    }
    if !node.rows.is_empty() {
        return Err(Error::Corrupt("inner rows"));
    }
    let count = node.children.len();
    if !(2..=MAX_CHILDREN).contains(&count) {
        return Err(Error::Corrupt("inner children"));
    }
    let mut total = 0u64;
    for (index, link) in node.children.iter().enumerate() {
        if link.pin.lane != Lane::Index {
            return Err(Error::Corrupt("child lane"));
        }
        if link.level == 0 || link.level != node.level - 1 {
            return Err(Error::Corrupt("child level"));
        }
        if link.lo.len() > MAX_KEY || link.hi.len() > MAX_KEY {
            return Err(Error::Corrupt("child key"));
        }
        if link.lo.as_slice() > link.hi.as_slice() {
            return Err(Error::Corrupt("child bounds"));
        }
        let child_min = 1u64
            .checked_shl(link.level - 1)
            .ok_or(Error::Corrupt("child level"))?;
        if link.count < child_min {
            return Err(Error::Corrupt("child count"));
        }
        if index > 0 && link.lo.as_slice() <= node.children[index - 1].hi.as_slice() {
            return Err(Error::Corrupt("child fence"));
        }
        total = total
            .checked_add(link.count)
            .ok_or(Error::Limit("count overflow"))?;
    }
    if total != node.count {
        return Err(Error::Corrupt("inner count"));
    }
    if node.children[0].lo.as_slice() != node.lo.as_slice()
        || node.children[count - 1].hi.as_slice() != node.hi.as_slice()
    {
        return Err(Error::Corrupt("inner bounds"));
    }
    Ok(())
}

fn read_node(io: &mut impl Pages, pin: &Blob) -> Result<Node> {
    if pin.lane != Lane::Index {
        return Err(Error::Corrupt("page lane"));
    }
    let raw = io.read(pin)?;
    if raw.len() > MAX_PAGE {
        return Err(Error::Corrupt("page size"));
    }
    if io.compact() {
        return compact::decode(&raw);
    }
    let node: Node = serde_json::from_slice(&raw)?;
    validate_node(&node)?;
    Ok(node)
}

fn stage_node(io: &mut impl Pages, node: &Node, previous: Option<&Blob>) -> Result<Blob> {
    validate_node(node)?;
    let raw = if io.compact() {
        compact::encode(node)?
    } else {
        serde_json::to_vec(node)?
    };
    if raw.len() > MAX_PAGE {
        return Err(Error::Limit("page size"));
    }
    let blob = io.stage(raw, previous)?;
    if blob.lane != Lane::Index {
        return Err(Error::Corrupt("staged lane"));
    }
    Ok(blob)
}

fn retire_pin(io: &mut impl Pages, pin: Blob) -> Result<()> {
    if pin.lane != Lane::Index {
        return Err(Error::Corrupt("retire lane"));
    }
    io.retire(pin)
}

fn validate_root(root: &Root) -> Result<()> {
    match root.top.as_ref() {
        None => {
            if root.height != 0 || root.count != 0 {
                return Err(Error::Corrupt("empty root"));
            }
        }
        Some(pin) => {
            if root.height == 0 || root.height > MAX_HEIGHT || root.count == 0 {
                return Err(Error::Corrupt("root descriptor"));
            }
            if pin.lane != Lane::Index {
                return Err(Error::Corrupt("root lane"));
            }
            let min = 1u64
                .checked_shl(root.height - 1)
                .ok_or(Error::Corrupt("root height"))?;
            if root.count < min {
                return Err(Error::Corrupt("root count"));
            }
        }
    }
    Ok(())
}

/// Verify the bounded root descriptor and its top node without descending.
pub(super) fn check(io: &mut impl Pages, root: &Root) -> Result<()> {
    validate_root(root)?;
    let Some(pin) = root.top.as_ref() else {
        return Ok(());
    };
    let node = read_node(io, pin)?;
    if node.level != root.height || node.count != root.count {
        return Err(Error::Corrupt("root node"));
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Seek {
    Get,
    Floor,
    Ceiling,
}

fn leaf_for(io: &mut impl Pages, root: &Root, key: &[u8], mode: Seek) -> Result<Option<Node>> {
    validate_root(root)?;
    let Some(top) = root.top.as_ref() else {
        return Ok(None);
    };
    let mut pin = top.clone();
    let mut expected: Option<Link> = None;
    loop {
        let node = read_node(io, &pin)?;
        if let Some(link) = &expected {
            if node.level != link.level
                || node.count != link.count
                || node.lo.as_slice() != link.lo.as_slice()
                || node.hi.as_slice() != link.hi.as_slice()
            {
                return Err(Error::Corrupt("child fence"));
            }
        } else if node.level != root.height || node.count != root.count {
            return Err(Error::Corrupt("root node"));
        }
        if node.level == 1 {
            return Ok(Some(node));
        }
        let children = &node.children;
        let upto = children.partition_point(|link| link.lo.as_slice() <= key);
        let index = match mode {
            Seek::Get | Seek::Floor => upto.saturating_sub(1),
            Seek::Ceiling => {
                if upto == 0 {
                    0
                } else if upto == children.len() {
                    children.len() - 1
                } else if children[upto - 1].hi.as_slice() >= key {
                    upto - 1
                } else {
                    upto
                }
            }
        };
        let link = &children[index];
        pin = link.pin.clone();
        expected = Some(link.clone());
    }
}

pub(super) fn get(io: &mut impl Pages, root: &Root, key: &[u8]) -> Result<Option<Vec<u8>>> {
    let Some(node) = leaf_for(io, root, key, Seek::Get)? else {
        return Ok(None);
    };
    let index = node.rows.partition_point(|row| row.k.as_slice() < key);
    if index < node.rows.len() && node.rows[index].k.as_slice() == key {
        Ok(Some(node.rows[index].v.clone()))
    } else {
        Ok(None)
    }
}

/// Greatest stored key less than or equal to `key`, inclusive.
pub(super) fn floor(io: &mut impl Pages, root: &Root, key: &[u8]) -> Result<Option<Pair>> {
    let Some(node) = leaf_for(io, root, key, Seek::Floor)? else {
        return Ok(None);
    };
    let index = node.rows.partition_point(|row| row.k.as_slice() <= key);
    if index == 0 {
        Ok(None)
    } else {
        let row = &node.rows[index - 1];
        Ok(Some((row.k.clone(), row.v.clone())))
    }
}

/// Smallest stored key greater than or equal to `key`, inclusive.
pub(super) fn ceiling(io: &mut impl Pages, root: &Root, key: &[u8]) -> Result<Option<Pair>> {
    let Some(node) = leaf_for(io, root, key, Seek::Ceiling)? else {
        return Ok(None);
    };
    let index = node.rows.partition_point(|row| row.k.as_slice() < key);
    if index == node.rows.len() {
        Ok(None)
    } else {
        let row = &node.rows[index];
        Ok(Some((row.k.clone(), row.v.clone())))
    }
}

mod compact;
mod update;

/// Only copied parents can introduce a new child. Verified unchanged
/// links therefore terminate this publication's recovery walk.
pub(super) fn changed(
    root: &Root,
    revision: u64,
    retained: &mut impl FnMut(&Blob) -> Result<()>,
    read: &mut impl FnMut(&Blob) -> Result<Vec<u8>>,
) -> Result<()> {
    validate_root(root)?;
    let Some(top) = &root.top else { return Ok(()) };
    if top.revision > revision {
        return Err(Error::Corrupt("future root page"));
    }
    if top.revision != revision {
        return retained(top);
    }
    let node = compact::decode(&read(top)?)?;
    if node.level != root.height || node.count != root.count {
        return Err(Error::Corrupt("changed root"));
    }
    let mut stack = node.children;
    while let Some(link) = stack.pop() {
        link.pin.validate()?;
        if link.pin.revision > revision {
            return Err(Error::Corrupt("future index link"));
        }
        if link.pin.revision != revision {
            retained(&link.pin)?;
            continue;
        }
        let node = compact::decode(&read(&link.pin)?)?;
        if node.level != link.level
            || node.count != link.count
            || node.lo != link.lo
            || node.hi != link.hi
        {
            return Err(Error::Corrupt("changed child fence"));
        }
        stack.extend(node.children);
    }
    Ok(())
}

pub(super) fn apply(
    io: &mut impl Pages,
    root: &Root,
    entries: &BTreeMap<Vec<u8>, Vec<u8>>,
) -> Result<Root> {
    update::apply(io, root, entries)
}

#[cfg(test)]
mod pleat;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(in crate::next) mod tuck;
