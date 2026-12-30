//! Small simple bipartite orientation controls around K_(2b,2b).

use serde_json::{Value, json};
use std::collections::BTreeSet;

struct Graph {
    b: usize,
    core_left: usize,
    core_right: usize,
    leaves: usize,
    edges: Vec<(usize, usize)>,
    leaf_edges: Vec<usize>,
}

impl Graph {
    fn left_count(&self) -> usize {
        self.core_left + self.leaves
    }

    fn vertices(&self) -> usize {
        self.left_count() + self.core_right
    }

    fn core_edges(&self) -> usize {
        self.core_left * self.core_right
    }

    /// Check simplicity, distinct endpoints, and distinct leaf neighbors.
    fn validate(&self) -> bool {
        let lc = self.left_count();
        let total = self.vertices();
        let mut seen = BTreeSet::new();
        for &(u, v) in &self.edges {
            assert!(u < lc, "left endpoint out of range");
            assert!((lc..total).contains(&v), "right endpoint out of range");
            assert_ne!(u, v, "loop");
            assert!(seen.insert((u, v)), "duplicate endpoint pair");
        }
        for &ei in &self.leaf_edges {
            assert!(
                (self.core_left..lc).contains(&self.edges[ei].0),
                "leaf edge must start at a leaf"
            );
        }
        let mut degrees = Vec::new();
        for l in 0..self.leaves {
            let id = self.core_left + l;
            let mut neighbors = BTreeSet::new();
            for &ei in &self.leaf_edges {
                let (u, v) = self.edges[ei];
                if u == id {
                    assert!(neighbors.insert(v), "leaf reuses a core neighbor");
                }
            }
            degrees.push(neighbors.len());
        }
        if let Some(&d) = degrees.first() {
            assert!(degrees.iter().all(|&x| x == d), "unequal leaf degrees");
            assert_eq!(self.leaf_edges.len(), self.leaves * d);
        }
        true
    }
}

fn build(b: usize, leaves: usize, include_new: bool) -> Graph {
    let core_left = 2 * b;
    let core_right = 2 * b;
    let left_count = core_left + leaves;
    let mut edges = Vec::new();
    for i in 0..core_left {
        for j in 0..core_right {
            edges.push((i, left_count + j));
        }
    }
    let mut leaf_edges = Vec::new();
    for l in 0..leaves {
        let leaf = core_left + l;
        for k in 0..b.saturating_sub(1) {
            let r = (l + k) % core_right;
            leaf_edges.push(edges.len());
            edges.push((leaf, left_count + r));
        }
        if include_new {
            let r = (l + b - 1) % core_right;
            leaf_edges.push(edges.len());
            edges.push((leaf, left_count + r));
        }
    }
    let g = Graph {
        b,
        core_left,
        core_right,
        leaves,
        edges,
        leaf_edges,
    };
    assert_eq!(g.core_edges(), 4 * b * b);
    assert!(g.validate());
    g
}

fn constructive_mask(g: &Graph) -> u64 {
    let lc = g.left_count();
    let mut mask = 0u64;
    for (i, &(u, v)) in g.edges.iter().enumerate() {
        if u >= g.core_left {
            continue; // bit 0 assigns a leaf edge to its leaf
        }
        let j = v - lc;
        let offset = (j + g.core_right - (u % g.core_right)) % g.core_right;
        if offset >= g.b {
            mask |= 1 << i; // assign to the core right endpoint
        }
    }
    mask
}

fn loads(g: &Graph, mask: u64) -> Vec<u8> {
    let mut counts = vec![0u8; g.vertices()];
    for (i, &(u, v)) in g.edges.iter().enumerate() {
        let at = if (mask >> i) & 1 == 0 { u } else { v };
        counts[at] += 1;
    }
    counts
}

fn off_example(g: &Graph, mask: u64, counts: &[u8]) -> Value {
    let mut off = 0;
    for &ei in &g.leaf_edges {
        if (mask >> ei) & 1 != 0 {
            off += 1;
        }
    }
    for &ei in &g.leaf_edges {
        if (mask >> ei) & 1 != 0 {
            let (leaf, core) = g.edges[ei];
            assert!(
                usize::from(counts[leaf]) < g.b,
                "off-core leaf edge should leave leaf slack"
            );
            return json!({
                "leaf": leaf - g.core_left,
                "target_core_right": core - g.left_count(),
                "leaf_load": counts[leaf],
                "core_load": counts[core],
                "capacity": g.b,
                "leaf_edges_off_leaf": off
            });
        }
    }
    unreachable!("off example requires a leaf edge on core")
}

struct Enumeration {
    orientations: u64,
    feasible: u64,
    forced_leaf: u64,
    off_leaf: u64,
    example: Option<Value>,
    constructive: bool,
    constructive_full: bool,
}

fn enumerate(g: &Graph) -> Enumeration {
    let e = g.edges.len();
    assert!(e < 63);
    let n = g.vertices();
    let total = 1u64 << e;
    let mut counts = [0u8; 64];
    let mut out = Enumeration {
        orientations: total,
        feasible: 0,
        forced_leaf: 0,
        off_leaf: 0,
        example: None,
        constructive: false,
        constructive_full: false,
    };
    for mask in 0..total {
        counts[..n].fill(0);
        let mut ok = true;
        for (i, &(u, v)) in g.edges.iter().enumerate() {
            let at = if (mask >> i) & 1 == 0 { u } else { v };
            counts[at] += 1;
            if usize::from(counts[at]) > g.b {
                ok = false;
                break;
            }
        }
        if !ok {
            continue;
        }
        out.feasible += 1;
        let mut all_on_leaf = true;
        for &ei in &g.leaf_edges {
            if (mask >> ei) & 1 != 0 {
                all_on_leaf = false;
                break;
            }
        }
        if all_on_leaf {
            out.forced_leaf += 1;
        } else {
            out.off_leaf += 1;
            if out.example.is_none() {
                out.example = Some(off_example(g, mask, &counts));
            }
        }
    }
    let cm = constructive_mask(g);
    let cl = loads(g, cm);
    out.constructive = cl.iter().all(|&x| usize::from(x) <= g.b)
        && g.leaf_edges.iter().all(|&ei| (cm >> ei) & 1 == 0);
    out.constructive_full = cl.iter().all(|&x| usize::from(x) == g.b);
    out
}

fn remove_core_edge(g: &Graph) -> Graph {
    assert!(g.core_edges() > 0);
    let mut edges = g.edges.clone();
    edges.remove(0);
    let leaf_edges = g
        .leaf_edges
        .iter()
        .map(|&i| if i > 0 { i - 1 } else { i })
        .collect();
    let out = Graph {
        b: g.b,
        core_left: g.core_left,
        core_right: g.core_right,
        leaves: g.leaves,
        edges,
        leaf_edges,
    };
    assert!(out.validate());
    out
}

fn nonorientable() -> Value {
    let b = 1;
    let core_left = 2;
    let core_right = 3;
    let mut edges = Vec::new();
    for i in 0..core_left {
        for j in 0..core_right {
            edges.push((i, core_left + j));
        }
    }
    let g = Graph {
        b,
        core_left,
        core_right,
        leaves: 0,
        edges,
        leaf_edges: Vec::new(),
    };
    assert!(g.validate());
    let r = enumerate(&g);
    let capacity = g.vertices() * b;
    assert_eq!(r.feasible, 0, "K_2,3 with b=1 must be nonorientable");
    assert!(g.edges.len() > capacity);
    json!({
        "name": "K_2,3",
        "b": b,
        "vertices": g.vertices(),
        "edges": g.edges.len(),
        "capacity": capacity,
        "edge_excess": g.edges.len() - capacity,
        "orientations": r.orientations,
        "feasible": r.feasible,
        "simple": true,
        "nonorientable": true
    })
}

pub fn verify() -> Value {
    let leaves = 2usize;
    let mut cases = Vec::new();
    let mut total_orientations = 0u64;
    let mut total_feasible = 0u64;
    for b in 1..=2usize {
        let before = build(b, leaves, false);
        let after = build(b, leaves, true);
        assert_eq!(before.edges.len(), 4 * b * b + leaves * (b - 1));
        assert_eq!(after.edges.len(), 4 * b * b + leaves * b);
        let rb = enumerate(&before);
        let ra = enumerate(&after);
        assert_eq!(rb.off_leaf, 0, "old graph must force leaf edges on leaves");
        assert_eq!(ra.off_leaf, 0, "new graph must force leaf edges on leaves");
        assert_eq!(rb.forced_leaf, rb.feasible);
        assert_eq!(ra.forced_leaf, ra.feasible);
        assert!(rb.feasible > 0 && ra.feasible > 0);
        assert!(rb.constructive && ra.constructive);
        assert!(ra.constructive_full, "intact core plus leaves full");
        let removed = remove_core_edge(&after);
        let rr = enumerate(&removed);
        assert!(rr.feasible > 0 && rr.off_leaf > 0 && rr.example.is_some());

        total_orientations += rb.orientations + ra.orientations + rr.orientations;
        total_feasible += rb.feasible + ra.feasible + rr.feasible;
        cases.push(json!({
            "b": b,
            "capacity": b,
            "core_vertices_per_side": 2 * b,
            "leaves": leaves,
            "leaf_degree": b,
            "leaf_neighbors_distinct": true,
            "simple": true,
            "distinct_endpoints": true,
            "before": {
                "edges": before.edges.len(),
                "orientations": rb.orientations,
                "feasible": rb.feasible,
                "forced_all_leaf_edges_on_leaves": rb.off_leaf == 0,
                "leaves_off_leaf": rb.off_leaf,
                "constructive_feasible": rb.constructive
            },
            "after": {
                "edges": after.edges.len(),
                "orientations": ra.orientations,
                "feasible": ra.feasible,
                "forced_all_leaf_edges_on_leaves": ra.off_leaf == 0,
                "leaves_off_leaf": ra.off_leaf,
                "constructive_feasible": ra.constructive,
                "constructive_full_from_core_and_leaves": ra.constructive_full
            },
            "after_removing_core_edge": {
                "edges": removed.edges.len(),
                "orientations": rr.orientations,
                "feasible": rr.feasible,
                "leaf_edges_off_leaf_total": rr.off_leaf,
                "low_load_example": rr.example
            }
        }));
    }
    let ne = nonorientable();
    total_orientations += ne["orientations"].as_u64().unwrap();
    json!({
        "model": "exhaustive_small_simple_bipartite_orientation",
        "rule": "each token edge assigned to one endpoint; every endpoint capacity b",
        "b_range": [1, 2],
        "cases": cases,
        "nonorientable_example": ne,
        "totals": {
            "orientations_checked": total_orientations,
            "feasible": total_feasible
        }
    })
}
