//! One XOR route per bounded region, keyed by (scoped ID, code depth).
use super::codec::{Id, Result, shard};
use super::map::Map;
use serde::Serialize;
use std::collections::BTreeSet;

pub const REGIONS: u8 = 2;
pub const MAX_DEPTH: usize = 16;
pub const MAX_LEAVES: usize = 64;
pub const MAX_NODES: usize = 2 * MAX_LEAVES - 1;
pub const MAX_REGION_MEMBERS: usize = 512;

pub fn region_of(name: &Id) -> u8 {
    (shard(name) & 1) as u8
}

pub fn bit_key(name: &Id, depth: u8) -> Vec<u8> {
    let mut key = Vec::with_capacity(17);
    key.extend_from_slice(name);
    key.push(depth);
    key
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Target {
    Recent { page: u16 },
    Perm { pages: Vec<u32>, pilot: Vec<u8> },
}

impl Target {
    fn encode(&self, out: &mut Vec<u8>) -> Result<()> {
        match self {
            Self::Recent { page } => {
                out.push(0);
                out.extend_from_slice(&page.to_le_bytes());
            }
            Self::Perm { pages, pilot } => {
                if pages.is_empty() || pages.len() > MAX_LEAVES {
                    return Err("target pages");
                }
                if pages.len() > 1 {
                    let map = Map::decode(pilot).map_err(|_| "bad pilot")?;
                    if map.runs() as usize != pages.len() {
                        return Err("pilot runs");
                    }
                } else if !pilot.is_empty() {
                    return Err("extra pilot");
                }
                let len = u16::try_from(pilot.len()).map_err(|_| "pilot length")?;
                out.push(1);
                out.push(pages.len() as u8);
                for page in pages {
                    out.extend_from_slice(&page.to_le_bytes());
                }
                out.extend_from_slice(&len.to_le_bytes());
                out.extend_from_slice(pilot);
            }
        }
        Ok(())
    }

    fn decode(c: &mut Cursor<'_>) -> Result<Self> {
        match c.byte()? {
            0 => Ok(Self::Recent { page: c.u16()? }),
            1 => {
                let n = usize::from(c.byte()?);
                if n == 0 || n > MAX_LEAVES {
                    return Err("target pages");
                }
                let mut pages = Vec::with_capacity(n);
                for _ in 0..n {
                    pages.push(c.u32()?);
                }
                let len = usize::from(c.u16()?);
                let pilot = c.take(len)?.to_vec();
                let target = Self::Perm { pages, pilot };
                let mut scratch = Vec::new();
                target.encode(&mut scratch)?;
                Ok(target)
            }
            _ => Err("target kind"),
        }
    }

    fn pilot_bytes(&self) -> usize {
        match self {
            Self::Recent { .. } => 0,
            Self::Perm { pilot, .. } => pilot.len(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Node {
    Leaf(Target),
    Branch(Box<Node>, Box<Node>),
}

impl Node {
    fn encode(&self, out: &mut Vec<u8>, depth: usize, nodes: &mut usize) -> Result<()> {
        *nodes += 1;
        if depth > MAX_DEPTH || *nodes > MAX_NODES {
            return Err("tree bound");
        }
        match self {
            Self::Leaf(target) => {
                out.push(0);
                target.encode(out)
            }
            Self::Branch(left, right) => {
                out.push(1);
                left.encode(out, depth + 1, nodes)?;
                right.encode(out, depth + 1, nodes)
            }
        }
    }
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.at.checked_add(n).ok_or("cursor wrap")?;
        let out = self.bytes.get(self.at..end).ok_or("cursor cut")?;
        self.at = end;
        Ok(out)
    }
    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
}

fn decode_node(c: &mut Cursor<'_>, depth: usize, nodes: &mut usize) -> Result<Node> {
    *nodes += 1;
    if depth > MAX_DEPTH || *nodes > MAX_NODES {
        return Err("tree bound");
    }
    match c.byte()? {
        0 => Ok(Node::Leaf(Target::decode(c)?)),
        1 => {
            let left = decode_node(c, depth + 1, nodes)?;
            let right = decode_node(c, depth + 1, nodes)?;
            Ok(Node::Branch(Box::new(left), Box::new(right)))
        }
        _ => Err("node tag"),
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Stats {
    pub leaves: usize,
    pub members: usize,
    pub equations: usize,
    pub max_depth: usize,
    pub tree_nodes: usize,
    pub map_bytes: usize,
    pub tree_bytes: usize,
    pub pilot_bytes: usize,
    pub route_bytes: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegionRoute {
    pub id: u8,
    pub bits: Vec<u8>,
    pub tree: Node,
}

impl RegionRoute {
    pub fn compose(
        id: u8,
        targets: &[Target],
        members: &[Vec<Id>],
        variable: bool,
    ) -> Result<(Self, Stats)> {
        if targets.is_empty() || targets.len() != members.len() || targets.len() > MAX_LEAVES {
            return Err("route shape");
        }
        let mut seen = BTreeSet::new();
        let mut total = 0usize;
        for list in members {
            if list.is_empty() {
                return Err("empty leaf");
            }
            total = total.checked_add(list.len()).ok_or("member wrap")?;
            for name in list {
                if region_of(name) != id {
                    return Err("foreign member");
                }
                if !seen.insert(*name) {
                    return Err("duplicate member");
                }
            }
        }
        if total > MAX_REGION_MEMBERS {
            return Err("region capacity");
        }
        let weights: Vec<u64> = members.iter().map(|m| m.len() as u64).collect();
        let (tree, paths) = if variable {
            build_variable(targets, &weights)?
        } else {
            build_fixed(targets)?
        };
        let mut entries = Vec::new();
        for (i, list) in members.iter().enumerate() {
            let path = &paths[i];
            for name in list {
                for (depth, &bit) in path.iter().enumerate() {
                    let depth = u8::try_from(depth).map_err(|_| "depth width")?;
                    entries.push((bit_key(name, depth), bit));
                }
            }
        }
        let map = Map::build(&entries, 2).map_err(|_| "bit map build")?;
        for (key, label) in &entries {
            if map.get(key) != *label {
                return Err("bit map route");
            }
        }
        let bits = map.encode();
        let route = Self { id, bits, tree };
        let tree_bytes = route.tree_bytes()?;
        let route_bytes = route.encode()?.len();
        let stats = Stats {
            leaves: targets.len(),
            members: total,
            equations: entries.len(),
            max_depth: paths.iter().map(Vec::len).max().unwrap_or(0),
            tree_nodes: route.node_count(),
            map_bytes: route.bits.len(),
            tree_bytes: tree_bytes.len(),
            pilot_bytes: targets.iter().map(Target::pilot_bytes).sum(),
            route_bytes,
        };
        Ok((route, stats))
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < 5 {
            return Err("route cut");
        }
        let id = bytes[0];
        if id >= REGIONS {
            return Err("route id");
        }
        let map_len = u32::from_le_bytes(bytes[1..5].try_into().unwrap()) as usize;
        let map_end = 5usize.checked_add(map_len).ok_or("route wrap")?;
        let bits = bytes.get(5..map_end).ok_or("route map cut")?.to_vec();
        let map = Map::decode(&bits).map_err(|_| "route map")?;
        if map.runs() != 2 {
            return Err("route map runs");
        }
        let mut cursor = Cursor {
            bytes: bytes.get(map_end..).ok_or("route cut")?,
            at: 0,
        };
        let mut nodes = 0;
        let tree = decode_node(&mut cursor, 0, &mut nodes)?;
        if cursor.at != cursor.bytes.len() {
            return Err("route trailing");
        }
        Ok(Self { id, bits, tree })
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut tree = Vec::new();
        let mut nodes = 0;
        self.tree.encode(&mut tree, 0, &mut nodes)?;
        let map_len = u32::try_from(self.bits.len()).map_err(|_| "map length")?;
        let mut out = vec![self.id];
        out.extend_from_slice(&map_len.to_le_bytes());
        out.extend_from_slice(&self.bits);
        out.extend_from_slice(&tree);
        Ok(out)
    }

    fn tree_bytes(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        let mut nodes = 0;
        self.tree.encode(&mut out, 0, &mut nodes)?;
        Ok(out)
    }

    fn node_count(&self) -> usize {
        fn count(n: &Node) -> usize {
            match n {
                Node::Leaf(_) => 1,
                Node::Branch(a, b) => 1 + count(a) + count(b),
            }
        }
        count(&self.tree)
    }

    pub fn map(&self) -> Result<Map> {
        let map = Map::decode(&self.bits).map_err(|_| "route map")?;
        if map.runs() != 2 {
            return Err("route map runs");
        }
        Ok(map)
    }

    pub fn trail(&self, map: &Map, name: &Id) -> Result<(Target, Vec<u8>)> {
        let mut node = &self.tree;
        let mut depth = 0usize;
        let mut path = Vec::new();
        loop {
            match node {
                Node::Leaf(target) => return Ok((target.clone(), path)),
                Node::Branch(left, right) => {
                    if depth >= MAX_DEPTH {
                        return Err("route depth");
                    }
                    let bit = map.get(&bit_key(name, depth as u8));
                    if bit > 1 {
                        return Err("route bit");
                    }
                    path.push(bit);
                    node = if bit == 0 { left } else { right };
                    depth += 1;
                }
            }
        }
    }

    pub fn leaves(&self) -> Vec<Target> {
        fn walk(node: &Node, out: &mut Vec<Target>) {
            match node {
                Node::Leaf(t) => out.push(t.clone()),
                Node::Branch(a, b) => {
                    walk(a, out);
                    walk(b, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.tree, &mut out);
        out
    }
}

fn build_fixed(targets: &[Target]) -> Result<(Node, Vec<Vec<u8>>)> {
    let k = targets.len();
    let mut depth = 0usize;
    while (1usize << depth) < k {
        depth += 1;
    }
    if depth > MAX_DEPTH || (1usize << depth) > MAX_LEAVES {
        return Err("fixed tree bound");
    }
    fn build(start: usize, depth: usize, targets: &[Target], k: usize) -> Node {
        if depth == 0 {
            let idx = if start < k { start } else { 0 };
            return Node::Leaf(targets[idx].clone());
        }
        let half = 1usize << (depth - 1);
        Node::Branch(
            Box::new(build(start, depth - 1, targets, k)),
            Box::new(build(start + half, depth - 1, targets, k)),
        )
    }
    let paths = (0..k)
        .map(|leaf| {
            (0..depth)
                .map(|shift| ((leaf >> (depth - 1 - shift)) & 1) as u8)
                .collect()
        })
        .collect();
    Ok((build(0, depth, targets, k), paths))
}

struct HuffWalk<'a> {
    k: usize,
    targets: &'a [Target],
    left: &'a [Option<usize>],
    right: &'a [Option<usize>],
    paths: Vec<Vec<u8>>,
    nodes: usize,
}

impl HuffWalk<'_> {
    fn go(&mut self, idx: usize, cur: &mut Vec<u8>, depth: usize) -> Result<Node> {
        self.nodes += 1;
        if depth > MAX_DEPTH || self.nodes > MAX_NODES {
            return Err("variable tree bound");
        }
        if idx < self.k {
            self.paths[idx] = cur.clone();
            return Ok(Node::Leaf(self.targets[idx].clone()));
        }
        let l = self.left[idx].ok_or("left missing")?;
        let r = self.right[idx].ok_or("right missing")?;
        cur.push(0);
        let left_node = self.go(l, cur, depth + 1)?;
        cur.pop();
        cur.push(1);
        let right_node = self.go(r, cur, depth + 1)?;
        cur.pop();
        Ok(Node::Branch(Box::new(left_node), Box::new(right_node)))
    }
}

fn build_variable(targets: &[Target], weights: &[u64]) -> Result<(Node, Vec<Vec<u8>>)> {
    let k = targets.len();
    if weights.contains(&0) {
        return Err("zero weight");
    }
    if k == 1 {
        return Ok((Node::Leaf(targets[0].clone()), vec![Vec::new()]));
    }
    let mut weight = weights.to_vec();
    let mut order: Vec<usize> = (0..k).collect();
    let mut left: Vec<Option<usize>> = vec![None; k];
    let mut right: Vec<Option<usize>> = vec![None; k];
    let mut roots: Vec<usize> = (0..k).collect();
    let mut next_order = k;
    while roots.len() > 1 {
        roots.sort_by_key(|&i| (weight[i], order[i]));
        let a = roots.remove(0);
        let b = roots.remove(0);
        let idx = weight.len();
        weight.push(weight[a].checked_add(weight[b]).ok_or("weight wrap")?);
        order.push(next_order);
        next_order += 1;
        left.push(Some(a));
        right.push(Some(b));
        roots.push(idx);
    }
    let mut walker = HuffWalk {
        k,
        targets,
        left: &left,
        right: &right,
        paths: vec![Vec::new(); k],
        nodes: 0,
    };
    let tree = walker.go(roots[0], &mut Vec::new(), 0)?;
    Ok((tree, walker.paths))
}

pub fn encode_targets(targets: &[Target]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    for target in targets {
        target.encode(&mut out)?;
    }
    Ok(out)
}
