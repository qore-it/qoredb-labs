use super::super::super::super::{Blob, Error, Lane};
use super::super::super::{Link, MAX_KEY, MAX_ROWS, MAX_VALUE, Node, Row};
use super::{HEADER, LITERAL, MAX_RECIPE, decode, encode};

fn blob(id: u64, revision: u64, bytes: u64) -> Blob {
    Blob {
        lane: Lane::Index,
        revision,
        id,
        bytes,
        digest: format!("{id:064x}"),
    }
}

fn link(id: u64, level: u32, count: u64, lo: &[u8], hi: &[u8]) -> Link {
    Link {
        pin: blob(id, 9, 128),
        level,
        count,
        lo: lo.to_vec(),
        hi: hi.to_vec(),
    }
}

fn kv(k: &str, v: &str) -> (Vec<u8>, Vec<u8>) {
    (k.as_bytes().to_vec(), v.as_bytes().to_vec())
}

fn leaf(rows: Vec<(Vec<u8>, Vec<u8>)>) -> Node {
    let rows: Vec<Row> = rows.into_iter().map(|(k, v)| Row { k, v }).collect();
    let lo = rows[0].k.clone();
    let hi = rows[rows.len() - 1].k.clone();
    let count = rows.len() as u64;
    Node {
        level: 1,
        count,
        lo,
        hi,
        rows,
        children: Vec::new(),
    }
}

fn inner(level: u32, children: Vec<Link>) -> Node {
    let lo = children[0].lo.clone();
    let hi = children[children.len() - 1].hi.clone();
    let count = children.iter().map(|child| child.count).sum();
    Node {
        level,
        count,
        lo,
        hi,
        rows: Vec::new(),
        children,
    }
}

fn roundtrip(base: &Node, target: &Node) -> Vec<u8> {
    let recipe = encode(base, target).expect("encode recipe");
    let decoded = decode(base, &recipe).expect("decode recipe");
    assert_eq!(&decoded, target);
    assert_eq!(encode(base, &decoded).expect("reencode"), recipe);
    assert_eq!(encode(base, target).expect("repeat encode"), recipe);
    recipe
}

fn rejected(base: &Node, recipe: &[u8]) {
    assert!(
        matches!(decode(base, recipe), Err(Error::Corrupt(_))),
        "expected corrupt recipe rejection"
    );
}

fn put_u16(raw: &mut [u8], at: usize, value: u16) {
    raw[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(raw: &mut [u8], at: usize, value: u32) {
    raw[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

#[test]
fn identical_leaf_copies_every_row() {
    let base = leaf(vec![kv("a", "1"), kv("c", "2")]);
    let recipe = roundtrip(&base, &base);
    let mut expected = Vec::new();
    expected.extend_from_slice(b"QDBWEFTP");
    expected.extend_from_slice(&1u16.to_le_bytes());
    expected.extend_from_slice(&1u32.to_le_bytes());
    expected.extend_from_slice(&2u16.to_le_bytes());
    expected.extend_from_slice(&[0, 1]);
    assert_eq!(recipe, expected);
    assert_eq!(recipe.len(), HEADER + 2);
}

#[test]
fn inserted_removed_and_changed_rows() {
    let four = leaf(vec![kv("a", "1"), kv("b", "2"), kv("c", "3"), kv("d", "4")]);
    let removed = leaf(vec![kv("a", "1"), kv("c", "3"), kv("d", "4")]);
    let recipe = roundtrip(&four, &removed);
    assert_eq!(recipe.len(), HEADER + 3);
    assert_eq!(&recipe[HEADER..], &[0u8, 2, 3][..]);

    let two = leaf(vec![kv("a", "1"), kv("c", "3")]);
    let inserted = leaf(vec![kv("a", "1"), kv("b", "2"), kv("c", "3")]);
    let recipe = roundtrip(&two, &inserted);
    assert_eq!(&recipe[..8], &b"QDBWEFTP"[..]);
    assert_eq!(u16::from_le_bytes([recipe[8], recipe[9]]), 1);
    assert_eq!(
        u32::from_le_bytes([recipe[10], recipe[11], recipe[12], recipe[13]]),
        1
    );
    assert_eq!(u16::from_le_bytes([recipe[14], recipe[15]]), 3);
    assert_eq!(recipe[HEADER], 0);
    assert_eq!(recipe[HEADER + 1], LITERAL);
    let start = HEADER + 2;
    assert_eq!(&recipe[start..start + 4], &[1u8, 0, 1, 0][..]);
    assert_eq!(recipe[start + 4], b'b');
    assert_eq!(recipe[start + 5], b'2');
    assert_eq!(recipe[start + 6], 1);
    assert_eq!(recipe.len(), HEADER + 2 + 6 + 1);

    let one = leaf(vec![kv("a", "1")]);
    let changed = leaf(vec![kv("a", "99")]);
    let recipe = roundtrip(&one, &changed);
    assert_eq!(recipe[HEADER], LITERAL);
    assert_eq!(recipe.len(), HEADER + 1 + 4 + 1 + 2);
}

#[test]
fn changed_inserted_and_removed_links() {
    let l1 = link(1, 1, 1, b"a", b"b");
    let l2 = link(2, 1, 1, b"c", b"d");
    let l3 = link(3, 1, 1, b"e", b"f");
    let base = inner(2, vec![l1.clone(), l2.clone(), l3.clone()]);

    let mut modified = l2;
    modified.pin = blob(2, 17, 256);
    let changed = inner(2, vec![l1.clone(), modified, l3.clone()]);
    let recipe = roundtrip(&base, &changed);
    assert_eq!(recipe.len(), HEADER + 1 + 1 + 70 + 1);
    assert_eq!(recipe[HEADER], 0);
    assert_eq!(recipe[HEADER + 1], LITERAL);
    assert_eq!(recipe[HEADER + 1 + 1 + 70], 2);

    let inserted = inner(2, vec![l1.clone(), link(4, 1, 2, b"g", b"h")]);
    let recipe = roundtrip(&base, &inserted);
    assert_eq!(recipe[HEADER], 0);
    assert_eq!(recipe[HEADER + 1], LITERAL);
    assert_eq!(recipe.len(), HEADER + 1 + 1 + 70);

    let removed = inner(2, vec![l1, l3]);
    let recipe = roundtrip(&base, &removed);
    assert_eq!(recipe.len(), HEADER + 2);
    assert_eq!(&recipe[HEADER..], &[0u8, 2][..]);
}

#[test]
fn all_cuts_and_trailing_bytes_rejected() {
    let leaf_base = leaf(vec![kv("a", "1"), kv("c", "3")]);
    let leaf_target = leaf(vec![kv("a", "1"), kv("b", "2"), kv("c", "3")]);
    let leaf_recipe = encode(&leaf_base, &leaf_target).expect("leaf recipe");
    for len in 0..leaf_recipe.len() {
        rejected(&leaf_base, &leaf_recipe[..len]);
    }
    let mut trailing = leaf_recipe.clone();
    trailing.push(0);
    rejected(&leaf_base, &trailing);
    let mut trailing = leaf_recipe.clone();
    trailing.extend_from_slice(&[LITERAL, 0xff]);
    rejected(&leaf_base, &trailing);

    let l1 = link(1, 1, 1, b"a", b"b");
    let l2 = link(2, 1, 1, b"c", b"d");
    let base = inner(2, vec![l1.clone(), l2.clone()]);
    let mut modified = l2;
    modified.pin = blob(2, 12, 256);
    let target = inner(2, vec![l1, modified]);
    let recipe = encode(&base, &target).expect("link recipe");
    for len in 0..recipe.len() {
        rejected(&base, &recipe[..len]);
    }
    let mut trailing = recipe;
    trailing.push(0);
    rejected(&base, &trailing);
}

#[test]
fn malformed_header_tags_and_counts_rejected() {
    let base = leaf(vec![kv("a", "1"), kv("b", "2")]);
    let recipe = encode(&base, &base).expect("recipe");
    assert_eq!(recipe.len(), HEADER + 2);

    let mut bad = recipe.clone();
    bad[0] ^= 0x20;
    rejected(&base, &bad);
    for version in [0u16, 2, u16::MAX] {
        let mut bad = recipe.clone();
        put_u16(&mut bad, 8, version);
        rejected(&base, &bad);
    }
    let mut bad = recipe.clone();
    put_u32(&mut bad, 10, 2);
    rejected(&base, &bad);
    for count in [0u16, MAX_ROWS as u16 + 1, u16::MAX] {
        let mut bad = recipe.clone();
        put_u16(&mut bad, 14, count);
        rejected(&base, &bad);
    }
    let mut bad = recipe.clone();
    put_u16(&mut bad, 14, 1);
    rejected(&base, &bad);
    let mut bad = recipe.clone();
    put_u16(&mut bad, 14, 3);
    rejected(&base, &bad);
    for tag in [17u8, LITERAL + 1, u8::MAX] {
        let mut bad = recipe.clone();
        bad[HEADER] = tag;
        rejected(&base, &bad);
        let mut bad = recipe.clone();
        bad[HEADER + 1] = tag;
        rejected(&base, &bad);
    }
    rejected(&base, &vec![0u8; MAX_RECIPE + 1]);
}

#[test]
fn invalid_subscripts_and_base_rejected() {
    let base = leaf(vec![kv("a", "1"), kv("b", "2")]);
    let recipe = encode(&base, &base).expect("recipe");
    for tag in [2u8, 3, 15] {
        let mut bad = recipe.clone();
        bad[HEADER] = tag;
        rejected(&base, &bad);
        let mut bad = recipe.clone();
        bad[HEADER + 1] = tag;
        rejected(&base, &bad);
    }
    let mut dup = recipe.clone();
    dup[HEADER + 1] = 0;
    rejected(&base, &dup);

    let mut broken = base.clone();
    broken.rows.swap(0, 1);
    assert!(encode(&broken, &base).is_err());
    assert!(encode(&base, &broken).is_err());
    rejected(&broken, &recipe);

    let l1 = link(1, 1, 1, b"a", b"b");
    let l2 = link(2, 1, 1, b"c", b"d");
    let inner_base = inner(2, vec![l1, l2]);
    let inner_recipe = encode(&inner_base, &inner_base).expect("inner recipe");
    let mut bad = inner_recipe;
    bad[HEADER + 1] = 2;
    rejected(&inner_base, &bad);
}

#[test]
fn wrong_kind_or_level_rejected() {
    let leaf_node = leaf(vec![kv("a", "1")]);
    let inner_node = inner(
        2,
        vec![link(1, 1, 1, b"a", b"b"), link(2, 1, 1, b"c", b"d")],
    );
    assert!(encode(&leaf_node, &inner_node).is_err());
    assert!(encode(&inner_node, &leaf_node).is_err());
    let leaf_recipe = encode(&leaf_node, &leaf_node).expect("leaf recipe");
    rejected(&inner_node, &leaf_recipe);
    let inner_recipe = encode(&inner_node, &inner_node).expect("inner recipe");
    rejected(&leaf_node, &inner_recipe);
}

#[test]
fn malformed_row_and_link_literals_rejected() {
    let base = leaf(vec![kv("a", "1"), kv("c", "3")]);
    let target = leaf(vec![kv("a", "1"), kv("b", "2"), kv("c", "3")]);
    let recipe = encode(&base, &target).expect("row recipe");
    let start = HEADER + 2;
    for key_len in [MAX_KEY as u16 + 1, u16::MAX] {
        let mut bad = recipe.clone();
        put_u16(&mut bad, start, key_len);
        rejected(&base, &bad);
    }
    for val_len in [MAX_VALUE as u16 + 1, u16::MAX] {
        let mut bad = recipe.clone();
        put_u16(&mut bad, start + 2, val_len);
        rejected(&base, &bad);
    }
    let mut out_of_order = recipe;
    out_of_order[start + 4] = b'z';
    rejected(&base, &out_of_order);

    let l1 = link(1, 1, 1, b"a", b"b");
    let l2 = link(2, 1, 1, b"c", b"d");
    let l3 = link(3, 1, 1, b"e", b"f");
    let base = inner(2, vec![l1.clone(), l2.clone(), l3]);
    let mut modified = l2;
    modified.pin = blob(2, 21, 256);
    let target = inner(2, vec![l1, modified]);
    let recipe = encode(&base, &target).expect("link recipe");
    let start = HEADER + 2;
    for lo_len in [MAX_KEY as u16 + 1, u16::MAX] {
        let mut bad = recipe.clone();
        put_u16(&mut bad, start + 64, lo_len);
        rejected(&base, &bad);
    }
    for hi_len in [MAX_KEY as u16 + 1, u16::MAX] {
        let mut bad = recipe.clone();
        put_u16(&mut bad, start + 66, hi_len);
        rejected(&base, &bad);
    }
    let mut bad = recipe.clone();
    bad[start..start + 8].fill(0);
    rejected(&base, &bad);
    let mut bad = recipe.clone();
    put_u32(&mut bad, start + 16, 0);
    rejected(&base, &bad);
    let mut bad = recipe.clone();
    put_u32(&mut bad, start + 52, 2);
    rejected(&base, &bad);
    let mut bad = recipe.clone();
    bad[start + 56..start + 64].fill(0);
    rejected(&base, &bad);
    let mut bad = recipe;
    bad[start + 68] = b'z';
    rejected(&base, &bad);
}
