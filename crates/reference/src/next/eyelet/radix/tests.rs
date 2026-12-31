use super::{Bill, Radix};
use std::collections::BTreeSet;

#[derive(Clone)]
struct Node {
    level: u64,
    slots: Vec<Option<usize>>,
}

#[derive(Clone)]
struct Tree {
    nodes: Vec<Node>,
    root: usize,
    packs: u64,
    height: u64,
}

impl Tree {
    fn build(packs: u64) -> Self {
        if packs == 0 {
            return Self {
                nodes: Vec::new(),
                root: 0,
                packs: 0,
                height: 0,
            };
        }
        let mut nodes = Vec::new();
        let leaves = packs.div_ceil(4);
        let mut level_nodes = Vec::new();
        for leaf in 0..leaves {
            let entries = (packs - leaf * 4).min(4);
            let id = nodes.len();
            nodes.push(Node {
                level: 1,
                slots: vec![None; entries as usize],
            });
            level_nodes.push(id);
        }
        let mut level = 1;
        while level_nodes.len() > 1 {
            let mut next = Vec::new();
            for chunk in level_nodes.chunks(4) {
                let id = nodes.len();
                nodes.push(Node {
                    level: level + 1,
                    slots: chunk.iter().map(|&child| Some(child)).collect(),
                });
                next.push(id);
            }
            level_nodes = next;
            level += 1;
        }
        let root = level_nodes[0];
        Self {
            nodes,
            root,
            packs,
            height: level,
        }
    }

    fn size(&self, id: usize) -> u64 {
        let node = &self.nodes[id];
        let slot = if node.level == 1 { 45 } else { 52 };
        38 + slot * node.slots.len() as u64
    }

    fn path(&self, pack: u64) -> Vec<usize> {
        assert!(pack < self.packs);
        let mut out = Vec::new();
        let mut id = self.root;
        let mut level = self.height;
        loop {
            out.push(id);
            if level == 1 {
                return out;
            }
            let digit = ((pack / pow4(level - 1)) % 4) as usize;
            id = self.nodes[id].slots[digit].expect("dense child");
            level -= 1;
        }
    }

    fn existing_path(&self, pack: u64) -> Vec<usize> {
        if self.packs == 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut id = self.root;
        let mut level = self.height;
        loop {
            if (pack / pow4(level)) * pow4(level) >= self.packs {
                return out;
            }
            out.push(id);
            if level == 1 {
                return out;
            }
            let digit = ((pack / pow4(level - 1)) % 4) as usize;
            match self.nodes[id].slots.get(digit).and_then(|slot| *slot) {
                Some(child) => {
                    id = child;
                    level -= 1;
                }
                None => return out,
            }
        }
    }

    fn live(&self) -> u64 {
        (0..self.nodes.len()).map(|id| self.size(id)).sum()
    }
}

fn pow4(level: u64) -> u64 {
    let mut value = 1;
    for _ in 0..level {
        value *= 4;
    }
    value
}

#[derive(Default)]
struct Step {
    packs: u64,
    height: u64,
    live: u64,
    lookup_visits: u64,
    append_visits: u64,
    read_bytes: u64,
    shared_reads: u64,
    shared_bytes: u64,
    writes: u64,
    write_bytes: u64,
}

fn oracle_step(pre: &Tree, positions: &[u64], append: bool) -> (Step, Tree) {
    let mut seen = BTreeSet::new();
    let mut lookup_visits = 0;
    let mut append_visits = 0;
    let mut read_bytes = 0;
    for &position in positions {
        let Some(pack) = position.checked_sub(1) else {
            continue;
        };
        if pack >= pre.packs {
            continue;
        }
        for id in pre.path(pack) {
            lookup_visits += 1;
            read_bytes += pre.size(id);
            seen.insert(id);
        }
    }

    let mut writes = 0;
    let mut write_bytes = 0;
    let post = if append {
        let pack = pre.packs;
        for id in pre.existing_path(pack) {
            append_visits += 1;
            read_bytes += pre.size(id);
            seen.insert(id);
        }
        let post = Tree::build(pack + 1);
        for id in post.path(pack) {
            writes += 1;
            write_bytes += post.size(id);
        }
        post
    } else {
        pre.clone()
    };

    let step = Step {
        packs: post.packs,
        height: post.height,
        live: post.live(),
        lookup_visits,
        append_visits,
        read_bytes,
        shared_reads: seen.len() as u64,
        shared_bytes: seen.iter().map(|&id| pre.size(id)).sum(),
        writes,
        write_bytes,
    };
    (step, post)
}

fn assert_bill(bill: &Bill, step: &Step) {
    assert_eq!(bill.packs, step.packs);
    assert_eq!(bill.height, step.height);
    assert_eq!(bill.live_bytes, step.live);
    assert_eq!(bill.lookup_visits, step.lookup_visits);
    assert_eq!(bill.append_visits, step.append_visits);
    assert_eq!(bill.read_bytes, step.read_bytes);
    assert_eq!(bill.shared_reads, step.shared_reads);
    assert_eq!(bill.shared_bytes, step.shared_bytes);
    assert_eq!(bill.writes, step.writes);
    assert_eq!(bill.write_bytes, step.write_bytes);
}

fn probes(packs: u64) -> Vec<u64> {
    if packs == 0 {
        return vec![1];
    }
    vec![1, packs, 1, packs / 2 + 1, packs + 1, 0]
}

#[test]
fn growth_boundary_shared_reads_and_interval_reset() {
    let mut radix = Radix::default();
    let mut pre = Tree::build(0);
    for _ in 0..4 {
        let (step, post) = oracle_step(&pre, &[], true);
        radix.observe(&[], true);
        assert_bill(&radix.finish(), &step);
        pre = post;
    }
    assert_eq!(pre.packs, 4);

    let positions = [1, 1, 4, 5, 0];
    let (step, post) = oracle_step(&pre, &positions, true);
    radix.observe(&positions, true);
    let bill = radix.finish();
    assert_bill(&bill, &step);
    assert_eq!(bill.packs, 5);
    assert_eq!(bill.height, 2);
    assert_eq!(bill.live_bytes, 443);
    assert_eq!(bill.lookup_visits, 3);
    assert_eq!(bill.read_bytes, 654);
    assert_eq!(bill.shared_reads, 1);
    assert_eq!(bill.shared_bytes, 218);
    assert_eq!(bill.append_visits, 0);
    assert_eq!(bill.writes, 2);
    assert_eq!(bill.write_bytes, 225);

    let cleared = radix.finish();
    assert_eq!(cleared.packs, post.packs);
    assert_eq!(cleared.height, post.height);
    assert_eq!(cleared.live_bytes, post.live());
    assert_eq!(cleared.lookup_visits, 0);
    assert_eq!(cleared.append_visits, 0);
    assert_eq!(cleared.read_bytes, 0);
    assert_eq!(cleared.shared_reads, 0);
    assert_eq!(cleared.shared_bytes, 0);
    assert_eq!(cleared.writes, 0);
    assert_eq!(cleared.write_bytes, 0);
}

#[test]
fn growth_and_257_to_514_match_explicit_oracle() {
    let mut radix = Radix::default();
    let mut pre = Tree::build(0);
    for _ in 0..257 {
        let positions = probes(pre.packs);
        let (step, post) = oracle_step(&pre, &positions, true);
        radix.observe(&positions, true);
        let bill = radix.finish();
        assert_bill(&bill, &step);
        if pre.packs == 256 {
            assert_eq!(bill.packs, 257);
            assert_eq!(bill.height, 5);
            assert_eq!(bill.live_bytes, 19613);
            assert_eq!(bill.append_visits, 0);
            assert_eq!(bill.writes, 5);
            assert_eq!(bill.write_bytes, 495);
        }
        pre = post;
    }
    assert_eq!(pre.packs, 257);

    let mut expected = Step::default();
    for _ in 257..514 {
        let positions = probes(pre.packs);
        let (step, post) = oracle_step(&pre, &positions, true);
        expected.lookup_visits += step.lookup_visits;
        expected.append_visits += step.append_visits;
        expected.read_bytes += step.read_bytes;
        expected.shared_reads += step.shared_reads;
        expected.shared_bytes += step.shared_bytes;
        expected.writes += step.writes;
        expected.write_bytes += step.write_bytes;
        radix.observe(&positions, true);
        pre = post;
    }
    let bill = radix.finish();
    assert_eq!(bill.packs, 514);
    assert_eq!(bill.height, 5);
    assert_eq!(bill.live_bytes, pre.live());
    assert_eq!(bill.lookup_visits, expected.lookup_visits);
    assert_eq!(bill.append_visits, expected.append_visits);
    assert_eq!(bill.read_bytes, expected.read_bytes);
    assert_eq!(bill.shared_reads, expected.shared_reads);
    assert_eq!(bill.shared_bytes, expected.shared_bytes);
    assert_eq!(bill.writes, expected.writes);
    assert_eq!(bill.write_bytes, expected.write_bytes);

    let cleared = radix.finish();
    assert_eq!(cleared.packs, 514);
    assert_eq!(cleared.height, 5);
    assert_eq!(cleared.live_bytes, pre.live());
    assert_eq!(cleared.writes, 0);
    assert_eq!(cleared.write_bytes, 0);
    assert_eq!(cleared.read_bytes, 0);
}
