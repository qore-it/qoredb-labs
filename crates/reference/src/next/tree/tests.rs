use super::super::{Blob, Error, Lane, Result};
use super::{Node, Pages, Root, apply, ceiling, check, floor, get};
use std::collections::{BTreeMap, BTreeSet};

struct Mem {
    pages: BTreeMap<(u64, u64), Vec<u8>>,
    next: u64,
    reads: Vec<(u64, u64)>,
    staged: Vec<(u64, u64)>,
    retired: Vec<(u64, u64)>,
}

impl Mem {
    fn new() -> Self {
        Self {
            pages: BTreeMap::new(),
            next: 1,
            reads: Vec::new(),
            staged: Vec::new(),
            retired: Vec::new(),
        }
    }

    fn key(blob: &Blob) -> (u64, u64) {
        (blob.revision, blob.id)
    }

    fn clear_log(&mut self) {
        self.reads.clear();
        self.staged.clear();
        self.retired.clear();
    }

    fn node(&self, blob: &Blob) -> Node {
        let raw = self.pages.get(&Self::key(blob)).expect("page missing");
        serde_json::from_slice(raw).expect("node json")
    }

    fn put_node(&mut self, blob: &Blob, node: &Node) {
        let raw = serde_json::to_vec(node).expect("encode node");
        self.pages.insert(Self::key(blob), raw);
    }

    fn remove(&mut self, blob: &Blob) {
        self.pages.remove(&Self::key(blob));
    }
}

impl Pages for Mem {
    fn read(&mut self, pin: &Blob) -> Result<Vec<u8>> {
        if pin.lane != Lane::Index {
            return Err(Error::Corrupt("test lane"));
        }
        let key = Self::key(pin);
        self.reads.push(key);
        self.pages
            .get(&key)
            .cloned()
            .ok_or(Error::Corrupt("missing page"))
    }

    fn stage(&mut self, raw: Vec<u8>, _previous: Option<&Blob>) -> Result<Blob> {
        let id = self.next;
        self.next = self.next.checked_add(1).ok_or(Error::Limit("test id"))?;
        let blob = Blob {
            lane: Lane::Index,
            revision: 1,
            id,
            bytes: raw.len() as u64,
            digest: format!("{id:064x}"),
        };
        self.pages.insert((1, id), raw);
        self.staged.push((1, id));
        Ok(blob)
    }

    fn retire(&mut self, pin: Blob) -> Result<()> {
        let key = Self::key(&pin);
        self.retired.push(key);
        self.pages.remove(&key);
        Ok(())
    }
}

fn must<T>(result: Result<T>) -> T {
    result.unwrap_or_else(|_| panic!("unexpected error"))
}

fn key(n: u64) -> Vec<u8> {
    n.to_be_bytes().to_vec()
}

fn val(n: u64) -> Vec<u8> {
    format!("value-{n}").into_bytes()
}

fn probes(lo: u64, hi: u64) -> Vec<Vec<u8>> {
    let mut out = vec![Vec::new(), vec![0xff; 9]];
    for n in lo..=hi {
        out.push(key(n));
        let mut middle = key(n);
        middle.push(0);
        out.push(middle);
    }
    out
}

fn compare(io: &mut Mem, root: &Root, map: &BTreeMap<Vec<u8>, Vec<u8>>, queries: &[Vec<u8>]) {
    must(check(io, root));
    assert_eq!(root.count(), map.len() as u64);
    for query in queries {
        assert_eq!(must(get(io, root, query)), map.get(query).cloned(), "get");
        assert_eq!(
            must(floor(io, root, query)),
            map.range(..=query.clone())
                .next_back()
                .map(|(key, value)| (key.clone(), value.clone())),
            "floor"
        );
        assert_eq!(
            must(ceiling(io, root, query)),
            map.range(query.clone()..)
                .next()
                .map(|(key, value)| (key.clone(), value.clone())),
            "ceiling"
        );
    }
}

#[test]
fn empty_tree_and_empty_apply() {
    let mut io = Mem::new();
    let root = Root::default();
    assert_eq!(root.height(), 0);
    assert_eq!(root.count(), 0);
    must(check(&mut io, &root));
    assert_eq!(must(get(&mut io, &root, b"a")), None);
    assert_eq!(must(floor(&mut io, &root, b"a")), None);
    assert_eq!(must(ceiling(&mut io, &root, b"a")), None);
    io.clear_log();
    let same = must(apply(&mut io, &root, &BTreeMap::new()));
    assert_eq!(same, root);
    assert!(io.reads.is_empty());
    assert!(io.staged.is_empty());
    assert!(io.retired.is_empty());
    let raw = serde_json::to_vec(&root).expect("encode root");
    let decoded: Root = serde_json::from_slice(&raw).expect("decode root");
    assert_eq!(decoded, root);
}

#[test]
fn batch_upsert_matches_btree_map() {
    let mut io = Mem::new();
    let mut root = Root::default();
    let mut map = BTreeMap::new();
    let mut first = BTreeMap::new();
    for n in (0..20u64).step_by(2) {
        first.insert(key(n), val(n));
    }
    map.extend(first.clone());
    root = must(apply(&mut io, &root, &first));
    assert_eq!(root.height(), 1);
    compare(&mut io, &root, &map, &probes(0, 30));

    let mut second = BTreeMap::new();
    for n in [0u64, 4, 8] {
        second.insert(key(n), val(n + 1000));
    }
    for n in [1u64, 3, 5, 21, 22, 23, 24] {
        second.insert(key(n), val(n + 2000));
    }
    map.extend(second.clone());
    let old = root.clone();
    root = must(apply(&mut io, &root, &second));
    assert_ne!(root, old);
    assert_eq!(root.height(), 2);
    compare(&mut io, &root, &map, &probes(0, 30));
}

#[test]
fn grows_levels_and_deep_update_retires_once() {
    let mut io = Mem::new();
    let mut root = Root::default();
    let mut map = BTreeMap::new();
    for batch_index in 0..20u64 {
        let mut batch = BTreeMap::new();
        for index in 0..25u64 {
            let n = batch_index * 25 + index;
            batch.insert(key(n * 3), val(n));
        }
        map.extend(batch.clone());
        root = must(apply(&mut io, &root, &batch));
    }
    assert!(root.height() >= 3);
    compare(&mut io, &root, &map, &probes(0, 30));
    compare(&mut io, &root, &map, &probes(1490, 1500));

    let mut deep = BTreeMap::new();
    deep.insert(key(150 * 3), val(77777));
    map.extend(deep.clone());
    io.clear_log();
    let old_root = root.clone();
    root = must(apply(&mut io, &root, &deep));
    must(check(&mut io, &root));
    assert_eq!(root.count(), map.len() as u64);
    assert_eq!(must(get(&mut io, &root, &key(450))), Some(val(77777)));
    let height = root.height() as usize;
    assert_eq!(io.retired.len(), height);
    let mut unique = BTreeSet::new();
    assert!(io.retired.iter().all(|key| unique.insert(*key)));
    assert_eq!(unique.len(), height);
    let old_top = old_root.top.as_ref().expect("old root pin");
    let old_top_key = Mem::key(old_top);
    assert_eq!(
        io.retired.iter().filter(|key| **key == old_top_key).count(),
        1
    );
    let mut staged = BTreeSet::new();
    assert!(io.staged.iter().all(|key| staged.insert(*key)));
    compare(&mut io, &root, &map, &probes(445, 455));

    let mut same = BTreeMap::new();
    same.insert(key(450), val(77777));
    io.clear_log();
    let unchanged = must(apply(&mut io, &root, &same));
    assert_eq!(unchanged, root);
    assert!(io.staged.is_empty());
    assert!(io.retired.is_empty());
}

#[test]
fn batch_split_stages_final_pages_and_retires_old_once() {
    let mut io = Mem::new();
    let mut map = BTreeMap::new();
    for n in 0..400u64 {
        map.insert(key(n * 10), val(n));
    }
    let mut root = must(apply(&mut io, &Root::default(), &map));
    assert_eq!(root.height(), 3);
    must(check(&mut io, &root));
    let old_top = root.top.as_ref().expect("top pin").clone();
    let old_top_node = io.node(&old_top);
    let untouched_child = old_top_node.children[1].pin.clone();
    let target = key(1000);
    let mut path = vec![old_top.clone()];
    let mut node = old_top_node;
    loop {
        if node.level == 1 {
            break;
        }
        let index = node
            .children
            .partition_point(|link| link.lo.as_slice() <= target.as_slice())
            .saturating_sub(1);
        let next = node.children[index].pin.clone();
        path.push(next.clone());
        node = io.node(&next);
    }
    assert_eq!(path.len(), 3);
    let old_leaf_pin = path.last().expect("leaf pin").clone();
    let old_leaf_rows = io.node(&old_leaf_pin).rows.len();
    let mut burst = BTreeMap::new();
    for block in 0..5u64 {
        let base = 1000 + block * 10;
        for offset in 1..=9u64 {
            burst.insert(key(base + offset), val(10000 + block * 10 + offset));
        }
    }
    map.extend(burst.clone());
    io.clear_log();
    root = must(apply(&mut io, &root, &burst));
    assert_eq!(root.count(), map.len() as u64);
    must(check(&mut io, &root));
    let new_leaves = (old_leaf_rows + burst.len()).div_ceil(16);
    assert!(new_leaves > 1);
    assert_eq!(io.retired.len(), 3);
    let mut retired = BTreeSet::new();
    assert!(io.retired.iter().all(|key| retired.insert(*key)));
    assert!(retired.contains(&Mem::key(&old_leaf_pin)));
    let mut staged = BTreeSet::new();
    assert!(io.staged.iter().all(|key| staged.insert(*key)));
    assert_eq!(io.staged.len(), 2 + new_leaves);
    let new_top = io.node(root.top.as_ref().expect("new top pin"));
    assert_eq!(new_top.children[1].pin, untouched_child);
    assert!(!retired.contains(&Mem::key(&untouched_child)));
    compare(&mut io, &root, &map, &probes(980, 1120));
}

#[test]
fn shared_ancestors_retire_once_across_leaves() {
    let mut io = Mem::new();
    let mut map = BTreeMap::new();
    for n in 0..400u64 {
        map.insert(key(n), val(n));
    }
    let mut root = must(apply(&mut io, &Root::default(), &map));
    assert_eq!(root.height(), 3);
    let mut update = BTreeMap::new();
    update.insert(key(0), val(1000));
    update.insert(key(300), val(1300));
    map.extend(update.clone());
    io.clear_log();
    root = must(apply(&mut io, &root, &update));
    assert_eq!(root.height(), 3);
    assert_eq!(root.count(), 400);
    for log in [&io.reads, &io.retired, &io.staged] {
        assert_eq!(log.len(), 5);
        let mut unique = BTreeSet::new();
        assert!(log.iter().all(|key| unique.insert(*key)));
    }
    must(check(&mut io, &root));
    compare(&mut io, &root, &map, &probes(0, 40));
}

#[test]
fn corruption_is_refused() {
    let mut io = Mem::new();
    let mut map = BTreeMap::new();
    for n in 0..40u64 {
        map.insert(key(n), val(n));
    }
    let root = must(apply(&mut io, &Root::default(), &map));
    assert_eq!(root.height(), 2);
    let bad_empty = Root {
        height: 1,
        count: 1,
        top: None,
    };
    assert!(matches!(check(&mut io, &bad_empty), Err(Error::Corrupt(_))));
    assert!(matches!(
        get(&mut io, &bad_empty, b"x"),
        Err(Error::Corrupt(_))
    ));
    let bad_count = Root {
        height: root.height(),
        count: root.count() + 1,
        top: root.top.clone(),
    };
    assert!(matches!(check(&mut io, &bad_count), Err(Error::Corrupt(_))));
    assert!(matches!(
        get(&mut io, &bad_count, &key(1)),
        Err(Error::Corrupt(_))
    ));

    let top_pin = root.top.as_ref().expect("top pin").clone();
    let top = io.node(&top_pin);
    assert_eq!(top.children.len(), 3);
    let child_pin = top.children[1].pin.clone();
    let child_lo = top.children[1].lo.clone();
    let mut child_node = io.node(&child_pin);
    io.remove(&child_pin);
    must(check(&mut io, &root));
    assert!(matches!(
        get(&mut io, &root, &child_lo),
        Err(Error::Corrupt(_))
    ));
    assert!(matches!(
        floor(&mut io, &root, &child_lo),
        Err(Error::Corrupt(_))
    ));
    assert!(matches!(
        ceiling(&mut io, &root, &child_lo),
        Err(Error::Corrupt(_))
    ));
    let mut update = BTreeMap::new();
    update.insert(child_lo.clone(), val(9999));
    assert!(matches!(
        apply(&mut io, &root, &update),
        Err(Error::Corrupt(_))
    ));

    child_node.rows.swap(0, 1);
    io.put_node(&child_pin, &child_node);
    assert!(matches!(
        get(&mut io, &root, &child_lo),
        Err(Error::Corrupt(_))
    ));

    io.pages.insert(Mem::key(&top_pin), b"{bad".to_vec());
    assert!(matches!(check(&mut io, &root), Err(Error::Corrupt(_))));
    assert!(matches!(
        get(&mut io, &root, &key(1)),
        Err(Error::Corrupt(_))
    ));
}

#[test]
fn grows_through_four_levels_and_updates_deep_path() {
    let mut io = Mem::new();
    let mut map = BTreeMap::new();
    for n in 0..5000u64 {
        map.insert(key(n), val(n));
    }
    let mut root = must(apply(&mut io, &Root::default(), &map));
    assert_eq!(root.height(), 4);
    must(check(&mut io, &root));
    let raw = serde_json::to_vec(&root).expect("encode root");
    assert!(raw.len() < 2048, "root descriptor must stay bounded");

    let old_top_node = io.node(root.top.as_ref().expect("old top pin"));
    let mut update = BTreeMap::new();
    update.insert(key(2500), val(99999));
    map.extend(update.clone());
    io.clear_log();
    root = must(apply(&mut io, &root, &update));
    assert_eq!(root.height(), 4);
    assert_eq!(root.count(), map.len() as u64);
    assert_eq!(io.reads.len(), 4);
    assert_eq!(io.retired.len(), 4);
    assert_eq!(io.staged.len(), 4);
    must(check(&mut io, &root));
    let new_top_node = io.node(root.top.as_ref().expect("new top pin"));
    let preserved = old_top_node
        .children
        .iter()
        .zip(&new_top_node.children)
        .filter(|(old, new)| old.pin == new.pin)
        .count();
    assert_eq!(preserved, 1, "untouched root child must be reused");
    let untouched = old_top_node
        .children
        .iter()
        .find(|child| !io.retired.contains(&Mem::key(&child.pin)))
        .expect("untouched child");
    assert!(!io.retired.contains(&Mem::key(&untouched.pin)));
    compare(&mut io, &root, &map, &probes(2495, 2505));
}

#[test]
fn enforces_key_value_limits() {
    let mut io = Mem::new();
    let root = Root::default();
    let mut big_key = BTreeMap::new();
    big_key.insert(vec![7u8; 2049], vec![1u8]);
    assert!(matches!(
        apply(&mut io, &root, &big_key),
        Err(Error::Limit(_))
    ));
    let mut big_value = BTreeMap::new();
    big_value.insert(vec![1u8], vec![9u8; 2049]);
    assert!(matches!(
        apply(&mut io, &root, &big_value),
        Err(Error::Limit(_))
    ));
    let mut max = BTreeMap::new();
    max.insert(vec![b'k'; 2048], vec![b'v'; 2048]);
    let root = must(apply(&mut io, &root, &max));
    must(check(&mut io, &root));
    assert_eq!(
        must(get(&mut io, &root, &[b'k'; 2048])),
        Some(vec![b'v'; 2048])
    );
    let encoded = serde_json::to_vec(&root).expect("encode root");
    assert!(encoded.len() < 2048, "root descriptor must stay bounded");
    let decoded: Root = serde_json::from_slice(&encoded).expect("decode root");
    assert_eq!(decoded, root);
}
