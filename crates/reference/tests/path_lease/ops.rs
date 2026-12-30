//! Path-copy update staging, continuity checks and candidate verification.

use super::codec::Ordinal;
use super::format::{Format, Record};
use super::pages::{read_node, read_unit_for_entry, write_node, write_unit};
use super::schema::{LeaseWork, RUN_SIZE, Refusal, safe_relative};
use super::tree::{
    LeafEntry, Node, NodeAddr, PageRef, RADIX, RootMeta, Slot, digit_at, height_for_segments, pow4,
    prefix_at,
};
use std::path::Path;

pub struct Staged {
    pub candidate: RootMeta,
    pub superseded: Vec<PageRef>,
    pub created: Vec<PageRef>,
}

struct OldNode {
    addr: NodeAddr,
    node: Node,
}

fn empty_slots() -> Vec<Option<Slot>> {
    vec![None; RADIX]
}

pub fn create_tree(
    root: &Path,
    domain: &str,
    format: Format,
    unit_path: &str,
    records: &[Record],
    work: &mut LeaseWork,
) -> Result<(RootMeta, LeafEntry), Refusal> {
    let entry = write_unit(
        root,
        domain,
        Ordinal::ZERO,
        format,
        unit_path,
        records,
        work,
    )?;
    let mut slots = empty_slots();
    slots[0] = Some(Slot::Unit(entry.clone()));
    let node = Node {
        domain: domain.to_owned(),
        level: 1,
        prefix: Ordinal::ZERO,
        slots,
    };
    let (root_path, root_digest, root_bytes) = write_node(root, 1, &node, work)?;
    let meta = RootMeta {
        revision: 1,
        domain: domain.to_owned(),
        height: 1,
        segments: 1,
        records: records.len() as u64,
        root_path,
        root_digest,
        root_bytes,
    };
    meta.validate(domain)?;
    Ok((meta, entry))
}

pub fn locate_leaf(
    root: &Path,
    domain: &str,
    meta: &RootMeta,
    segment: Ordinal,
    work: &mut LeaseWork,
) -> Result<(LeafEntry, Vec<PageRef>), Refusal> {
    if segment.0 >= meta.segments as u128 {
        return Err(Refusal::BeyondHead);
    }
    let mut pages = Vec::new();
    let mut addr = NodeAddr {
        path: meta.root_path.clone(),
        digest: meta.root_digest,
        bytes: meta.root_bytes,
        level: meta.height,
        prefix: Ordinal::ZERO,
    };
    loop {
        let node = read_node(root, domain, &addr, work)?;
        work.path_steps += 1;
        pages.push(PageRef::node(&addr));
        let digit = digit_at(segment, addr.level)?;
        let slot = node.slots[digit].as_ref().ok_or(Refusal::Gap)?;
        if addr.level == 1 {
            let Slot::Unit(entry) = slot else {
                return Err(Refusal::WrongNode);
            };
            if entry.segment != segment {
                return Err(Refusal::WrongSegment);
            }
            pages.push(PageRef::unit(entry));
            return Ok((entry.clone(), pages));
        }
        let Slot::Child {
            path,
            digest,
            bytes,
        } = slot
        else {
            return Err(Refusal::WrongNode);
        };
        let prefix = Ordinal(addr.prefix.0 + digit as u128 * pow4(addr.level - 1)?);
        addr = NodeAddr {
            path: path.clone(),
            digest: *digest,
            bytes: *bytes,
            level: addr.level - 1,
            prefix,
        };
    }
}

fn collect_path(
    root: &Path,
    domain: &str,
    meta: &RootMeta,
    segment: Ordinal,
    work: &mut LeaseWork,
) -> Result<Vec<Option<OldNode>>, Refusal> {
    let mut old_nodes = Vec::with_capacity(meta.height as usize + 1);
    old_nodes.resize_with(meta.height as usize + 1, || None);
    let mut addr = NodeAddr {
        path: meta.root_path.clone(),
        digest: meta.root_digest,
        bytes: meta.root_bytes,
        level: meta.height,
        prefix: Ordinal::ZERO,
    };
    loop {
        let node = read_node(root, domain, &addr, work)?;
        let digit = digit_at(segment, addr.level)?;
        let child = node.slots[digit].clone();
        let level = addr.level as usize;
        old_nodes[level] = Some(OldNode {
            addr: addr.clone(),
            node,
        });
        if addr.level == 1 {
            break;
        }
        let Some(Slot::Child {
            path,
            digest,
            bytes,
        }) = child
        else {
            break;
        };
        let prefix = Ordinal(addr.prefix.0 + digit as u128 * pow4(addr.level - 1)?);
        addr = NodeAddr {
            path,
            digest,
            bytes,
            level: addr.level - 1,
            prefix,
        };
    }
    Ok(old_nodes)
}

pub fn stage_put(
    root: &Path,
    domain: &str,
    old: &RootMeta,
    entry: LeafEntry,
    work: &mut LeaseWork,
) -> Result<Staged, Refusal> {
    old.validate(domain)?;
    if safe_relative(&entry.path).is_none() {
        return Err(Refusal::InvalidPath);
    }
    if entry.segment.0 > old.segments as u128 {
        return Err(Refusal::Gap);
    }
    let adding = entry.segment.0 == old.segments as u128;
    let segments = if adding {
        old.segments.checked_add(1).ok_or(Refusal::Overflow)?
    } else {
        old.segments
    };
    let height = height_for_segments(segments)?;
    let revision = old.revision.checked_add(1).ok_or(Refusal::Overflow)?;
    let mut superseded = Vec::new();
    let mut created = Vec::new();
    let (root_path, root_digest, root_bytes) = if height > old.height {
        if height != old.height + 1 {
            return Err(Refusal::WrongLevel);
        }
        let mut slots = empty_slots();
        slots[digit_at(entry.segment, 1)?] = Some(Slot::Unit(entry.clone()));
        let leaf = Node {
            domain: domain.to_owned(),
            level: 1,
            prefix: prefix_at(entry.segment, 1)?,
            slots,
        };
        let mut lower = write_node(root, revision, &leaf, work)?;
        created.push(PageRef {
            path: lower.0.clone(),
            digest: lower.1,
            bytes: lower.2,
            kind: super::tree::PageKind::Node,
        });
        for level in 2..height {
            let mut slots = empty_slots();
            slots[digit_at(entry.segment, level)?] = Some(Slot::Child {
                path: lower.0.clone(),
                digest: lower.1,
                bytes: lower.2,
            });
            let node = Node {
                domain: domain.to_owned(),
                level,
                prefix: prefix_at(entry.segment, level)?,
                slots,
            };
            lower = write_node(root, revision, &node, work)?;
            created.push(PageRef {
                path: lower.0.clone(),
                digest: lower.1,
                bytes: lower.2,
                kind: super::tree::PageKind::Node,
            });
        }
        let mut root_slots = empty_slots();
        root_slots[0] = Some(Slot::Child {
            path: old.root_path.clone(),
            digest: old.root_digest,
            bytes: old.root_bytes,
        });
        let top_digit = digit_at(entry.segment, height)?;
        if top_digit == 0 {
            return Err(Refusal::WrongNode);
        }
        root_slots[top_digit] = Some(Slot::Child {
            path: lower.0,
            digest: lower.1,
            bytes: lower.2,
        });
        let node = Node {
            domain: domain.to_owned(),
            level: height,
            prefix: Ordinal::ZERO,
            slots: root_slots,
        };
        let top = write_node(root, revision, &node, work)?;
        created.push(PageRef {
            path: top.0.clone(),
            digest: top.1,
            bytes: top.2,
            kind: super::tree::PageKind::Node,
        });
        top
    } else {
        let old_nodes = collect_path(root, domain, old, entry.segment, work)?;
        if !adding && old_nodes[1].is_none() {
            return Err(Refusal::Gap);
        }
        for old_node in old_nodes.iter().take(height as usize + 1).skip(1).flatten() {
            superseded.push(PageRef::node(&old_node.addr));
        }
        if adding {
            let digit = digit_at(entry.segment, 1)?;
            if let Some(old_leaf_node) = &old_nodes[1]
                && old_leaf_node.node.slots[digit].is_some()
            {
                return Err(Refusal::Gap);
            }
        } else {
            let digit = digit_at(entry.segment, 1)?;
            let Some(Slot::Unit(old_leaf)) = old_nodes[1]
                .as_ref()
                .and_then(|n| n.node.slots[digit].as_ref())
            else {
                return Err(Refusal::Gap);
            };
            if old_leaf.logical_digest != entry.logical_digest {
                return Err(Refusal::ContentMismatch);
            }
            superseded.push(PageRef::unit(old_leaf));
        }
        let mut lower: Option<(String, [u8; 32], u64)> = None;
        for level in 1..=height {
            let prefix = prefix_at(entry.segment, level)?;
            let mut slots = match &old_nodes[level as usize] {
                Some(node) => node.node.slots.clone(),
                None => empty_slots(),
            };
            let digit = digit_at(entry.segment, level)?;
            if level == 1 {
                slots[digit] = Some(Slot::Unit(entry.clone()));
            } else {
                let (path, digest, bytes) = lower.as_ref().ok_or(Refusal::WrongNode)?;
                slots[digit] = Some(Slot::Child {
                    path: path.clone(),
                    digest: *digest,
                    bytes: *bytes,
                });
            }
            let node = Node {
                domain: domain.to_owned(),
                level,
                prefix,
                slots,
            };
            let written = write_node(root, revision, &node, work)?;
            created.push(PageRef {
                path: written.0.clone(),
                digest: written.1,
                bytes: written.2,
                kind: super::tree::PageKind::Node,
            });
            lower = Some(written);
        }
        lower.ok_or(Refusal::WrongNode)?
    };
    created.push(PageRef::unit(&entry));
    let records = segments
        .checked_mul(RUN_SIZE as u64)
        .ok_or(Refusal::Overflow)?;
    let candidate = RootMeta {
        revision,
        domain: domain.to_owned(),
        height,
        segments,
        records,
        root_path,
        root_digest,
        root_bytes,
    };
    candidate.validate(domain)?;
    Ok(Staged {
        candidate,
        superseded,
        created,
    })
}

fn address(meta: &RootMeta) -> Slot {
    Slot::Child {
        path: meta.root_path.clone(),
        bytes: meta.root_bytes,
        digest: meta.root_digest,
    }
}

fn children(
    root: &Path,
    domain: &str,
    slot: Slot,
    level: u8,
    segment: Ordinal,
    work: &mut LeaseWork,
) -> Result<Vec<Option<Slot>>, Refusal> {
    let Slot::Child {
        path,
        digest,
        bytes,
    } = slot
    else {
        return Err(Refusal::WrongNode);
    };
    let addr = NodeAddr {
        path,
        digest,
        bytes,
        level,
        prefix: prefix_at(segment, level)?,
    };
    Ok(read_node(root, domain, &addr, work)?.slots)
}

pub fn transition_check(
    root: &Path,
    domain: &str,
    old: &RootMeta,
    next: &RootMeta,
    segment: Ordinal,
    work: &mut LeaseWork,
) -> Result<(), Refusal> {
    old.validate(domain)?;
    next.validate(domain)?;
    if next.revision != old.revision.checked_add(1).ok_or(Refusal::Overflow)? {
        return Err(Refusal::StaleSelection);
    }
    let append = segment.0 == old.segments as u128;
    if segment.0 > old.segments as u128
        || next.segments
            != old
                .segments
                .checked_add(u64::from(append))
                .ok_or(Refusal::Overflow)?
    {
        return Err(Refusal::Gap);
    }
    let mut before = Some(address(old));
    let mut after = address(next);
    for level in (1..=next.height).rev() {
        let mut right = children(root, domain, after, level, segment, work)?;
        let mut left = if level > old.height {
            let mut slots = vec![None; right.len()];
            slots[0] = before;
            slots
        } else if let Some(slot) = before {
            children(root, domain, slot, level, segment, work)?
        } else {
            vec![None; right.len()]
        };
        let digit = digit_at(segment, level)?;
        after = right[digit].take().ok_or(Refusal::Gap)?;
        before = left[digit].take();
        if left != right {
            return Err(Refusal::ContentMismatch);
        }
    }
    let Slot::Unit(unit) = after else {
        return Err(Refusal::WrongNode);
    };
    if unit.segment != segment || unit.records != RUN_SIZE as u64 {
        return Err(Refusal::WrongCount);
    }
    match (before, append) {
        (None, true) => Ok(()),
        (Some(Slot::Unit(old)), false) if old.logical_digest == unit.logical_digest => Ok(()),
        _ => Err(Refusal::ContentMismatch),
    }
}

pub fn verify_candidate(
    root: &Path,
    domain: &str,
    candidate: &RootMeta,
    segment: Ordinal,
    expected: &[Record],
    work: &mut LeaseWork,
) -> Result<(), Refusal> {
    candidate.validate(domain)?;
    let (entry, _) = locate_leaf(root, domain, candidate, segment, work)?;
    let records = read_unit_for_entry(root, domain, &entry, work)?;
    if records != expected {
        return Err(Refusal::ContentMismatch);
    }
    Ok(())
}
