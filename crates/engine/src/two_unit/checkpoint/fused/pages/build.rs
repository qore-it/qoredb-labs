//! Copy-on-write rotation over immutable generation packs.
//!
//! A rotation reads the old header and only the map nodes on the changed paths,
//! writes the changed data pages, the copied map paths and one header into a
//! fresh pending file, and syncs it before publishing the generation.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;

use super::Built;
use super::map::{self, FANOUT, Header, MAX_GENERATIONS, Node, PAGE, ROOT_LEVEL, Ref};
use super::store::{Pending, Source, pending_path};
use crate::two_unit::checkpoint::disk::{self, Checkpoint};
use crate::two_unit::checkpoint::image::{Delta, PAGE_BYTES};
use crate::{Error, Result};

pub(super) fn append(
    root: &Path,
    base: Checkpoint,
    generation: u64,
    tip: u64,
    anchor: [u8; 32],
    delta: &Delta,
) -> Result<Built> {
    if generation <= base.generation {
        return Err(Error::Invalid("checkpoint generation does not advance"));
    }
    if generation >= MAX_GENERATIONS {
        return Err(Error::Limit(
            "indexed checkpoint generation is outside the pack bound",
        ));
    }
    if tip < base.through {
        return Err(Error::Invalid("checkpoint tip moves backwards"));
    }
    let pages = map::page_count(delta.len)?;
    for pair in delta.changes.windows(2) {
        if pair[0].0 >= pair[1].0 {
            return Err(Error::Invalid("delta pages are not strictly ascending"));
        }
    }
    if delta.changes.last().is_some_and(|(page, _)| *page >= pages) {
        return Err(Error::Invalid("delta page lies beyond the catalog length"));
    }

    let mut source = Source::new(root, base.generation);
    let base_header = read_header(&mut source, base)?;
    let base_pages = base.len.div_ceil(PAGE);
    let preserve = delta.preserve_pages.min(pages).min(base_pages);
    let keep_leaves = preserve.div_ceil(FANOUT);
    let keep_middles = keep_leaves.div_ceil(FANOUT);
    let last_page = pages - 1;
    let last_leaf = map::leaf_index(last_page);
    let tail = (delta.len % PAGE) as usize;
    let boundary = tail != 0;
    let trim = boundary && base.len > delta.len && last_page < preserve;
    let clearing = preserve < base_pages;

    let mut dirty: BTreeSet<u64> = delta
        .changes
        .iter()
        .map(|(page, _)| map::leaf_index(*page))
        .collect();
    if clearing && !preserve.is_multiple_of(FANOUT) {
        dirty.insert(map::leaf_index(preserve));
    }
    if trim {
        dirty.insert(last_leaf);
    }

    let mut out = Pending::create(pending_path(root, generation)).map_err(Error::Io)?;
    let mut data_blocks = 0;
    let mut map_blocks = 0;
    let mut leaf_refs: BTreeMap<u64, Ref> = BTreeMap::new();
    let mut cursor = 0;

    for &leaf in &dirty {
        let first = leaf * FANOUT;
        while cursor < delta.changes.len() && delta.changes[cursor].0 < first {
            cursor += 1;
        }
        let old = if leaf < keep_leaves {
            walk(&mut source, &base_header, 0, leaf)?
        } else {
            None
        };
        let mut node = old.map_or_else(Node::empty, |(node, _)| node);
        for position in 0..FANOUT as usize {
            let page = first + position as u64;
            if page >= pages {
                node.set(position, Ref::HOLE);
                continue;
            }
            if cursor < delta.changes.len() && delta.changes[cursor].0 == page {
                let mut bytes = *delta.changes[cursor].1;
                cursor += 1;
                if boundary && page == last_page {
                    bytes[tail..].fill(0);
                }
                let entry = write_page(&mut out, &mut data_blocks, generation, page, &bytes)?;
                node.set(position, entry);
                continue;
            }
            if page >= preserve {
                node.set(position, Ref::HOLE);
                continue;
            }
            if trim && page == last_page {
                let previous = node.entry(position);
                if previous.is_hole() {
                    continue;
                }
                let bytes = source
                    .data(
                        old.as_ref().map(|(_, reference)| reference),
                        &previous,
                        page,
                    )
                    .map_err(corrupt)?;
                let mut trimmed = *bytes;
                trimmed[tail..].fill(0);
                let entry = write_page(&mut out, &mut data_blocks, generation, page, &trimmed)?;
                node.set(position, entry);
            }
        }
        let reference = finish_node(&mut out, &mut map_blocks, generation, 0, leaf, old, node)?;
        leaf_refs.insert(leaf, reference);
    }

    let mut dirty_middle: BTreeSet<u64> = dirty.iter().map(|leaf| leaf / FANOUT).collect();
    if clearing && !keep_leaves.is_multiple_of(FANOUT) {
        dirty_middle.insert(keep_leaves / FANOUT);
    }
    let mut middle_refs: BTreeMap<u64, Ref> = BTreeMap::new();
    for &middle in &dirty_middle {
        let old = if middle < keep_middles {
            walk(&mut source, &base_header, 1, middle)?
        } else {
            None
        };
        let mut node = old.map_or_else(Node::empty, |(node, _)| node);
        for position in 0..FANOUT as usize {
            let leaf = middle * FANOUT + position as u64;
            if let Some(reference) = leaf_refs.get(&leaf) {
                node.set(position, *reference);
            } else if leaf >= keep_leaves {
                node.set(position, Ref::HOLE);
            }
        }
        let reference = finish_node(&mut out, &mut map_blocks, generation, 1, middle, old, node)?;
        middle_refs.insert(middle, reference);
    }

    let old = walk(&mut source, &base_header, ROOT_LEVEL, 0)?;
    let mut node = old.map_or_else(Node::empty, |(node, _)| node);
    for position in 0..FANOUT as usize {
        let middle = position as u64;
        if let Some(reference) = middle_refs.get(&middle) {
            node.set(position, *reference);
        } else if middle >= keep_middles {
            node.set(position, Ref::HOLE);
        }
    }
    let bytes = node.encode();
    let block = out.put(&bytes)?;
    map_blocks += 1;
    let root_ref = Ref::node(ROOT_LEVEL, 0, generation, block, map::hash(&bytes));

    let end = out.end();
    if end > map::MAX_PACK_BYTES {
        return Err(Error::Limit(
            "indexed generation pack exceeds the pack bound",
        ));
    }
    let header = Header {
        generation,
        tip,
        anchor,
        len: delta.len,
        end,
        data_blocks,
        map_blocks,
        root: root_ref,
    };
    let encoded = header.encode();
    if Header::decode(&encoded) != Some(header) {
        return Err(Error::Corrupt(
            "built generation header is not self-consistent",
        ));
    }
    let header_sha256 = out.seal(root, &disk::checkpoint_path(root, generation), &encoded)?;
    Ok(Built {
        check: Checkpoint {
            generation,
            through: tip,
            anchor,
            len: delta.len,
            header_sha256,
        },
        map_reads: source.map_reads,
        map_blocks_written: map_blocks,
        data_blocks_written: data_blocks,
        read_bytes: PAGE + source.reads,
        written_bytes: end,
    })
}

/// Reads the old header and the map node at `(level, index)`, if it exists.
fn walk(
    source: &mut Source,
    header: &Header,
    level: u8,
    index: u64,
) -> Result<Option<(Node, Ref)>> {
    let root_ref = header.root;
    let root = source
        .node(None, &root_ref, ROOT_LEVEL, 0)
        .map_err(corrupt)?;
    match level {
        ROOT_LEVEL => Ok(Some((root, root_ref))),
        1 => {
            let reference = root.entry(map::slot(index));
            if reference.is_hole() {
                return Ok(None);
            }
            let node = source
                .node(Some(&root_ref), &reference, 1, index)
                .map_err(corrupt)?;
            Ok(Some((node, reference)))
        }
        0 => {
            let middle = index / FANOUT;
            let middle_ref = root.entry(map::slot(middle));
            if middle_ref.is_hole() {
                return Ok(None);
            }
            let middle_node = source
                .node(Some(&root_ref), &middle_ref, 1, middle)
                .map_err(corrupt)?;
            let reference = middle_node.entry(map::slot(index));
            if reference.is_hole() {
                return Ok(None);
            }
            let node = source
                .node(Some(&middle_ref), &reference, 0, index)
                .map_err(corrupt)?;
            Ok(Some((node, reference)))
        }
        _ => Err(Error::Corrupt("checkpoint map level is out of range")),
    }
}

/// Reuses an unchanged node, writes a changed one, or drops an empty subtree.
fn finish_node(
    out: &mut Pending,
    written: &mut u64,
    generation: u64,
    level: u8,
    index: u64,
    old: Option<(Node, Ref)>,
    node: Node,
) -> Result<Ref> {
    if let Some((previous, reference)) = old
        && previous == node
    {
        return Ok(reference);
    }
    if node.is_empty() {
        return Ok(Ref::HOLE);
    }
    let bytes = node.encode();
    let block = out.put(&bytes)?;
    *written += 1;
    Ok(Ref::node(
        level,
        index,
        generation,
        block,
        map::hash(&bytes),
    ))
}

/// Writes one changed catalog page, or records a hole for an all-zero page.
fn write_page(
    out: &mut Pending,
    written: &mut u64,
    generation: u64,
    page: u64,
    bytes: &[u8; PAGE_BYTES],
) -> Result<Ref> {
    if bytes.iter().all(|byte| *byte == 0) {
        return Ok(Ref::HOLE);
    }
    let block = out.put(bytes)?;
    *written += 1;
    Ok(Ref::data(page, generation, block, map::hash(bytes)))
}

fn read_header(source: &mut Source, base: Checkpoint) -> Result<Header> {
    let file = source.file(base.generation).map_err(|error| {
        Error::Corrupt(match error.kind() {
            io::ErrorKind::NotFound => "checkpoint generation file is missing",
            _ => "checkpoint generation file is unreadable",
        })
    })?;
    let mut bytes = [0; PAGE_BYTES];
    file.read_exact_at(&mut bytes, 0)
        .map_err(|_| Error::Corrupt("checkpoint header is truncated"))?;
    if map::hash(&bytes) != base.header_sha256 {
        return Err(Error::Corrupt("checkpoint header digest mismatch"));
    }
    let header = Header::decode(&bytes).ok_or(Error::Corrupt("checkpoint header is damaged"))?;
    if header.generation != base.generation
        || header.len != base.len
        || header.tip != base.through
        || header.anchor != base.anchor
    {
        return Err(Error::Corrupt(
            "checkpoint header disagrees with its root entry",
        ));
    }
    Ok(header)
}

fn corrupt(_: io::Error) -> Error {
    Error::Corrupt("indexed checkpoint map is missing or damaged")
}
