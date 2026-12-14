//! Exact frontier of the documented edit shapes over the four page sizes.
//!
//! A leaf is opened only when it contains a strict interior cut. A node with no
//! interior cut that is wholly kept or wholly removed is one opaque summary.
//! New output parts are kept summaries, retained fragments and literals; every
//! gap between consecutive parts costs one internal merge.

use serde::Serialize;
use std::collections::BTreeSet;

pub const BASE: u64 = 100_000;
pub const NODE_BYTES: u64 = 64;
pub const SUMMARY_BYTES: u64 = 48;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum Shape {
    Dot,
    Shift,
    Scatter,
    Block,
    Fresh,
}

pub const SHAPES: [Shape; 5] = [
    Shape::Dot,
    Shape::Shift,
    Shape::Scatter,
    Shape::Block,
    Shape::Fresh,
];

impl Shape {
    pub fn name(self) -> &'static str {
        match self {
            Shape::Dot => "Dot",
            Shape::Shift => "Shift",
            Shape::Scatter => "Scatter",
            Shape::Block => "Block",
            Shape::Fresh => "Fresh",
        }
    }

    pub fn edits(self) -> Vec<Edit> {
        match self {
            Shape::Dot => vec![Edit::new(4097, 4098, 1)],
            Shape::Shift => vec![Edit::new(1, 1, 1), Edit::new(99_999, 100_000, 0)],
            Shape::Scatter => (0..8)
                .map(|i| {
                    let x = 17 + 12_500 * i;
                    Edit::new(x, x + 1, 1)
                })
                .collect(),
            Shape::Block => vec![Edit::new(4096, 8192, 4096)],
            Shape::Fresh => vec![Edit::new(0, BASE, BASE)],
        }
    }

    /// Number of costed edit operations (`12 B` each in the Log command).
    pub fn edit_ops(self) -> u64 {
        match self {
            Shape::Dot | Shape::Block | Shape::Fresh => 1,
            Shape::Shift => 2,
            Shape::Scatter => 8,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Edit {
    pub start: u64,
    pub end: u64,
    pub literal: u64,
}

impl Edit {
    fn new(start: u64, end: u64, literal: u64) -> Self {
        Self {
            start,
            end,
            literal,
        }
    }
    fn removes(self) -> bool {
        self.end > self.start
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Stats {
    pub page: u64,
    pub shape: &'static str,
    pub leaves: u64,
    pub tree_nodes: u64,
    pub tree_bytes: u64,
    pub kept_summaries: u64,
    pub dropped_summaries: u64,
    pub opened_leaves: u64,
    pub opened_bytes: u64,
    pub proof_old_bytes: u64,
    pub fragments: u64,
    pub fragment_bytes: u64,
    pub kept_bytes: u64,
    pub literals: u64,
    pub literal_bytes: u64,
    pub inherited_bytes: u64,
    pub removed_bytes: u64,
    pub output_parts: u64,
    pub merges: u64,
    pub new_nodes: u64,
    pub new_node_bytes: u64,
    pub index_rebuild_nodes: u64,
    pub leaf_hash_ns: u64,
    pub merge_ns: u64,
    pub work_ns: u64,
}

#[derive(Default, Clone, Debug)]
struct Acc {
    kept: u64,
    dropped: u64,
    kept_bytes: u64,
    opened: u64,
    opened_bytes: u64,
    removed: u64,
    fragments: u64,
    fragment_bytes: u64,
    leaf_hash_ns: u64,
}

pub fn leaves(page: u64) -> u64 {
    BASE.div_ceil(page)
}

fn hash_ns(bytes: u64) -> u64 {
    bytes.div_ceil(2) + 32 + 128
}

fn walk(lo: u64, hi: u64, page: u64, edits: &[Edit], cuts: &BTreeSet<u64>) -> Acc {
    let start = lo * page;
    let end = (hi * page).min(BASE);
    let interior = cuts.iter().any(|&c| start < c && c < end);
    let removed_whole = edits
        .iter()
        .any(|e| e.removes() && e.start <= start && end <= e.end);
    let overlaps = edits
        .iter()
        .any(|e| e.start < end && start < e.end && e.removes());
    // An insertion strictly inside a node still forces a split even though no byte is removed.
    let insertion_inside = edits
        .iter()
        .any(|e| !e.removes() && start < e.start && e.start < end);
    let kept_whole = !overlaps && !insertion_inside;
    if !interior && (removed_whole || kept_whole) {
        return Acc {
            kept: u64::from(kept_whole),
            dropped: u64::from(removed_whole),
            kept_bytes: if kept_whole { end - start } else { 0 },
            removed: if removed_whole { end - start } else { 0 },
            ..Acc::default()
        };
    }
    if hi - lo == 1 {
        let mut acc = Acc {
            opened: 1,
            opened_bytes: end - start,
            ..Acc::default()
        };
        let mut points: BTreeSet<u64> = [start, end].into_iter().collect();
        for e in edits {
            if (start..=end).contains(&e.start) {
                points.insert(e.start);
            }
            if (start..=end).contains(&e.end) {
                points.insert(e.end);
            }
        }
        for (&l, &r) in points.iter().zip(points.iter().skip(1)) {
            if r <= l {
                continue;
            }
            if edits
                .iter()
                .any(|e| e.removes() && e.start <= l && r <= e.end)
            {
                acc.removed += r - l;
            } else {
                acc.fragments += 1;
                acc.fragment_bytes += r - l;
                acc.leaf_hash_ns += hash_ns(r - l);
            }
        }
        return acc;
    }
    let half = (hi - lo) / 2;
    let a = walk(lo, lo + half, page, edits, cuts);
    let b = walk(lo + half, hi, page, edits, cuts);
    Acc {
        kept: a.kept + b.kept,
        dropped: a.dropped + b.dropped,
        kept_bytes: a.kept_bytes + b.kept_bytes,
        opened: a.opened + b.opened,
        opened_bytes: a.opened_bytes + b.opened_bytes,
        removed: a.removed + b.removed,
        fragments: a.fragments + b.fragments,
        fragment_bytes: a.fragment_bytes + b.fragment_bytes,
        leaf_hash_ns: a.leaf_hash_ns + b.leaf_hash_ns,
    }
}

pub fn stats(page: u64, shape: Shape) -> Stats {
    let leaves = leaves(page);
    let tree_nodes = 2 * leaves - 1;
    let tree_bytes = tree_nodes * NODE_BYTES;
    if shape == Shape::Fresh {
        let literal = BASE;
        return Stats {
            page,
            shape: shape.name(),
            leaves,
            tree_nodes,
            tree_bytes,
            kept_summaries: 0,
            dropped_summaries: 0,
            opened_leaves: 0,
            opened_bytes: 0,
            proof_old_bytes: 0,
            fragments: 0,
            fragment_bytes: 0,
            kept_bytes: 0,
            literals: 1,
            literal_bytes: literal,
            inherited_bytes: 0,
            removed_bytes: BASE,
            output_parts: 1,
            merges: 0,
            new_nodes: 1,
            new_node_bytes: NODE_BYTES,
            index_rebuild_nodes: tree_nodes,
            leaf_hash_ns: hash_ns(literal),
            merge_ns: 0,
            work_ns: hash_ns(literal),
        };
    }
    let edits = shape.edits();
    let cuts: BTreeSet<u64> = edits.iter().flat_map(|e| [e.start, e.end]).collect();
    let acc = walk(0, leaves, page, &edits, &cuts);
    let literals = edits.iter().filter(|e| e.literal > 0).count() as u64;
    let literal_bytes: u64 = edits.iter().map(|e| e.literal).sum();
    let literal_hash = edits
        .iter()
        .filter(|e| e.literal > 0)
        .map(|e| hash_ns(e.literal))
        .sum::<u64>();
    let summaries = acc.kept + acc.dropped;
    let proof_old_bytes = SUMMARY_BYTES * summaries + acc.opened_bytes + 4 * acc.opened;
    let output_parts = acc.kept + acc.fragments + literals;
    let merges = output_parts.saturating_sub(1);
    let new_nodes = acc.fragments + literals + merges;
    let leaf_hash_ns = acc.leaf_hash_ns + literal_hash;
    let merge_ns = 128 * merges;
    Stats {
        page,
        shape: shape.name(),
        leaves,
        tree_nodes,
        tree_bytes,
        kept_summaries: acc.kept,
        dropped_summaries: acc.dropped,
        opened_leaves: acc.opened,
        opened_bytes: acc.opened_bytes,
        proof_old_bytes,
        fragments: acc.fragments,
        fragment_bytes: acc.fragment_bytes,
        kept_bytes: acc.kept_bytes,
        literals,
        literal_bytes,
        inherited_bytes: BASE - acc.removed,
        removed_bytes: acc.removed,
        output_parts,
        merges,
        new_nodes,
        new_node_bytes: NODE_BYTES * new_nodes,
        index_rebuild_nodes: 0,
        leaf_hash_ns,
        merge_ns,
        work_ns: leaf_hash_ns + merge_ns,
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Window {
    pub opened_leaves: u64,
    pub opened_bytes: u64,
    pub summaries: u64,
    pub index_bytes: u64,
}

/// Base-coordinate window of the independent 4 KiB cold lookup.
pub fn lookup_window(shape: Shape, _page: u64) -> (u64, u64) {
    match shape {
        // The shift inserts one byte at offset 1, so the new page moves one byte left.
        Shape::Shift => (4095, 8191),
        _ => (4096, 8192),
    }
}

pub fn window(page: u64, start: u64, end: u64) -> Window {
    let (opened_leaves, opened_bytes, summaries) = window_walk(0, leaves(page), page, start, end);
    Window {
        opened_leaves,
        opened_bytes,
        summaries,
        index_bytes: SUMMARY_BYTES * summaries + opened_bytes + 4 * opened_leaves,
    }
}

fn window_walk(lo: u64, hi: u64, page: u64, ws: u64, we: u64) -> (u64, u64, u64) {
    let start = lo * page;
    let end = (hi * page).min(BASE);
    if end <= ws || we <= start {
        return (0, 0, 1);
    }
    if hi - lo == 1 {
        return (1, end - start, 0);
    }
    let half = (hi - lo) / 2;
    let a = window_walk(lo, lo + half, page, ws, we);
    let b = window_walk(lo + half, hi, page, ws, we);
    (a.0 + b.0, a.1 + b.1, a.2 + b.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn non_fresh(pages: &[u64]) -> Vec<Stats> {
        let mut out = Vec::new();
        for &page in pages {
            for shape in [Shape::Dot, Shape::Shift, Shape::Scatter, Shape::Block] {
                out.push(stats(page, shape));
            }
        }
        out
    }

    #[test]
    fn frontier_partitions_the_exact_base() {
        for s in non_fresh(&[256, 1024, 4096, 16384]) {
            assert_eq!(
                s.kept_bytes + s.fragment_bytes + s.removed_bytes,
                BASE,
                "{s:?}"
            );
            assert_eq!(s.kept_bytes + s.fragment_bytes, s.inherited_bytes, "{s:?}");
            assert_eq!(s.inherited_bytes + s.removed_bytes, BASE, "{s:?}");
            assert_eq!(
                s.proof_old_bytes,
                SUMMARY_BYTES * (s.kept_summaries + s.dropped_summaries)
                    + s.opened_bytes
                    + 4 * s.opened_leaves
            );
            assert_eq!(s.output_parts, s.kept_summaries + s.fragments + s.literals);
            assert_eq!(s.new_nodes, s.fragments + s.literals + s.merges);
            assert_eq!(s.merges, s.output_parts - 1);
        }
    }

    #[test]
    fn opened_leaf_counts_follow_the_documented_shapes() {
        for page in [256, 1024, 4096, 16384] {
            assert_eq!(stats(page, Shape::Dot).opened_leaves, 1, "page {page}");
            assert_eq!(stats(page, Shape::Shift).opened_leaves, 2, "page {page}");
        }
        for page in [256, 1024, 4096] {
            assert_eq!(stats(page, Shape::Scatter).opened_leaves, 8, "page {page}");
        }
        // At 16 KiB two scatter edits share leaf 3.
        assert_eq!(stats(16_384, Shape::Scatter).opened_leaves, 6);
        for page in [256, 1024, 4096] {
            assert_eq!(stats(page, Shape::Block).opened_leaves, 0, "page {page}");
        }
        assert_eq!(stats(16_384, Shape::Block).opened_leaves, 1);
    }

    #[test]
    fn shift_opens_a_short_last_leaf_and_one_insertion_leaf() {
        let s = stats(256, Shape::Shift);
        assert_eq!(s.opened_leaves, 2);
        assert_eq!(s.opened_bytes, 256 + 160);
        assert_eq!(s.fragments, 3);
        assert_eq!(s.literals, 1);
        assert_eq!(s.removed_bytes, 1);
    }

    #[test]
    fn block_boundaries_are_not_opened_until_they_are_interior() {
        assert_eq!(stats(256, Shape::Block).dropped_summaries, 5);
        assert_eq!(stats(1024, Shape::Block).dropped_summaries, 3);
        assert_eq!(stats(4096, Shape::Block).dropped_summaries, 1);
        assert_eq!(stats(16_384, Shape::Block).dropped_summaries, 0);
        assert_eq!(stats(16_384, Shape::Block).fragment_bytes, 12_288);
    }

    #[test]
    fn fresh_rebuilds_the_whole_index() {
        for page in [256, 1024, 4096, 16384] {
            let s = stats(page, Shape::Fresh);
            assert_eq!(s.proof_old_bytes, 0);
            assert_eq!(s.opened_leaves, 0);
            assert_eq!(s.new_nodes, 1);
            assert_eq!(s.new_node_bytes, NODE_BYTES);
            assert_eq!(s.index_rebuild_nodes, 2 * leaves(page) - 1);
            assert_eq!(s.literal_bytes, BASE);
            assert_eq!(s.inherited_bytes, 0);
        }
    }

    #[test]
    fn shift_window_crosses_one_more_leaf_than_identity() {
        let (ws, we) = lookup_window(Shape::Shift, 4096);
        assert_eq!((ws, we), (4095, 8191));
        for page in [256, 1024, 4096] {
            let shifted = window(page, ws, we);
            let identity = window(page, 4096, 8192);
            assert_eq!(
                shifted.opened_leaves,
                identity.opened_leaves + 1,
                "page {page}"
            );
        }
        // At 16 KiB both windows sit inside leaf 0.
        assert_eq!(window(16_384, 4095, 8191).opened_leaves, 1);
        assert_eq!(window(16_384, 4096, 8192).opened_leaves, 1);
    }

    #[test]
    fn lookup_index_traffic_is_exact_for_a_whole_leaf() {
        let w = window(4096, 4096, 8192);
        assert_eq!(w.opened_leaves, 1);
        assert_eq!(w.opened_bytes, 4096);
        assert_eq!(w.index_bytes, 48 * w.summaries + 4096 + 4);
    }
}
