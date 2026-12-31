use super::{Items, compare};
use crate::next::tree::pleat::recipe;
use crate::next::tree::{Link, Node, Row, compact};
use crate::next::{Blob, Lane};

fn check(base: &Node, target: &Node, expected: Items) {
    for node in [base, target] {
        let raw = compact::encode(node).expect("compact encode");
        assert_eq!(&compact::decode(&raw).expect("compact decode"), node);
    }
    let raw = recipe::encode(base, target).expect("recipe encode");
    assert_eq!(
        raw.len() as u64,
        expected.rows + expected.links + expected.tags
    );
    assert_eq!(&recipe::decode(base, &raw).expect("recipe decode"), target);
    assert_eq!(compare(base, target), expected);
}

fn pin(home: u64, slot: u64, revision: u64, bytes: u64) -> Blob {
    assert!(slot < 2);
    let id = 2 * home + slot;
    Blob {
        lane: Lane::Index,
        revision,
        id,
        bytes,
        digest: format!("{id:016x}{revision:016x}{bytes:016x}{:016x}", 0x5eed_u64),
    }
}

fn link(pin: Blob, level: u32, count: u64, lo: &str, hi: &str) -> Link {
    Link {
        pin,
        level,
        count,
        lo: lo.as_bytes().to_vec(),
        hi: hi.as_bytes().to_vec(),
    }
}

fn leaf(rows: &[(&str, &str)]) -> Node {
    let rows: Vec<Row> = rows
        .iter()
        .map(|&(k, v)| Row {
            k: k.as_bytes().to_vec(),
            v: v.as_bytes().to_vec(),
        })
        .collect();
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

#[test]
fn shifted_and_permuted_ordinals() {
    let base = leaf(&[("a", "1"), ("b", "2"), ("c", "3"), ("d", "4")]);
    let inserted = leaf(&[("a", "1"), ("b", "2"), ("c", "3"), ("d", "4"), ("e", "5")]);
    let items = Items {
        rows: 6,
        links: 0,
        pins: 0,
        tags: 21,
    };
    check(&base, &inserted, items);
    let raw = recipe::encode(&base, &inserted).unwrap();
    assert_eq!(&raw[16..21], &[0, 1, 2, 3, 16]);

    let removed = leaf(&[("b", "2"), ("c", "3"), ("d", "4")]);
    let items = Items {
        rows: 0,
        links: 0,
        pins: 0,
        tags: 19,
    };
    check(&base, &removed, items);
    let raw = recipe::encode(&base, &removed).unwrap();
    assert_eq!(&raw[16..], &[1, 2, 3]);

    let mixed = leaf(&[("a", "1"), ("c", "33"), ("d", "4"), ("y", "9")]);
    let items = Items {
        rows: 13,
        links: 0,
        pins: 0,
        tags: 20,
    };
    check(&base, &mixed, items);
    let raw = recipe::encode(&base, &mixed).unwrap();
    assert_eq!((raw[16], raw[17], raw[25], raw[26]), (0, 16, 3, 16));
}

#[test]
fn split_and_truncated_leaves() {
    let base = leaf(&[
        ("a", "1"),
        ("b", "2"),
        ("c", "3"),
        ("d", "4"),
        ("e", "5"),
        ("f", "6"),
    ]);
    let left = leaf(&[("a", "1"), ("b", "2"), ("c", "3")]);
    let items = Items {
        rows: 0,
        links: 0,
        pins: 0,
        tags: 19,
    };
    check(&base, &left, items);
    let raw = recipe::encode(&base, &left).unwrap();
    assert_eq!(&raw[16..], &[0, 1, 2]);

    let right = leaf(&[("d", "4"), ("e", "55"), ("x", "9")]);
    let items = Items {
        rows: 13,
        links: 0,
        pins: 0,
        tags: 19,
    };
    check(&base, &right, items);
    let raw = recipe::encode(&base, &right).unwrap();
    assert_eq!((raw[16], raw[17], raw[25]), (3, 16, 16));

    let truncated = leaf(&[("b", "2"), ("c", "3")]);
    let items = Items {
        rows: 0,
        links: 0,
        pins: 0,
        tags: 18,
    };
    check(&base, &truncated, items);
}

#[test]
fn changed_revision_with_same_fences_and_two_updates() {
    let p1 = pin(1, 0, 9, 128);
    let p2_base = pin(2, 0, 9, 128);
    let p2_mid = pin(2, 1, 10, 128);
    let p2_latest = pin(2, 0, 11, 128);
    let p3 = pin(3, 0, 9, 128);
    let base = inner(
        2,
        vec![
            link(p1.clone(), 1, 1, "a", "b"),
            link(p2_base.clone(), 1, 1, "c", "d"),
            link(p3.clone(), 1, 1, "e", "f"),
        ],
    );
    let mid = inner(
        2,
        vec![
            link(p1.clone(), 1, 1, "a", "b"),
            link(p2_mid.clone(), 1, 1, "c", "d"),
            link(p3.clone(), 1, 1, "e", "f"),
        ],
    );
    let latest = inner(
        2,
        vec![
            link(p1, 1, 1, "a", "b"),
            link(p2_latest, 1, 1, "c", "d"),
            link(p3, 1, 1, "e", "f"),
        ],
    );
    assert_eq!(p2_base.id / 2, p2_mid.id / 2);
    assert_eq!(p2_base.id / 2, 2);
    assert_eq!(p2_base.id, 4);
    assert_eq!(latest.children[1].pin.id, p2_base.id);
    let items = Items {
        rows: 0,
        links: 70,
        pins: 52,
        tags: 19,
    };
    check(&base, &mid, items);
    check(&base, &latest, items);
    check(&mid, &latest, items);
}

#[test]
#[should_panic(expected = "child pin disagreement")]
fn altered_pin_same_identity_is_rejected() {
    let p1 = pin(1, 0, 9, 128);
    let p2 = pin(2, 0, 9, 128);
    let base = inner(
        2,
        vec![
            link(p1.clone(), 1, 1, "a", "b"),
            link(p2.clone(), 1, 1, "c", "d"),
        ],
    );
    let mut altered = p2;
    altered.digest = "a".repeat(64);
    let target = inner(
        2,
        vec![link(p1, 1, 1, "a", "b"), link(altered, 1, 1, "c", "d")],
    );
    let _ = compare(&base, &target);
}

#[test]
#[should_panic(expected = "child pin disagreement")]
fn physical_slot_remap_same_identity_is_rejected() {
    let p1 = pin(1, 0, 9, 128);
    let p2 = pin(2, 0, 9, 128);
    let base = inner(
        2,
        vec![link(p1.clone(), 1, 1, "a", "b"), link(p2, 1, 1, "c", "d")],
    );
    let remapped = pin(2, 1, 9, 128);
    assert_eq!(base.children[1].pin.id / 2, remapped.id / 2);
    let target = inner(
        2,
        vec![link(p1, 1, 1, "a", "b"), link(remapped, 1, 1, "c", "d")],
    );
    let _ = compare(&base, &target);
}

#[test]
fn physical_slot_remap_respects_identity_and_omits_pin() {
    let p1 = pin(1, 0, 9, 128);
    let p2 = pin(2, 1, 9, 128);
    assert_eq!(p2.id / 2, 2);
    let base = inner(
        2,
        vec![
            link(p1.clone(), 1, 1, "a", "b"),
            link(p2.clone(), 1, 1, "c", "d"),
        ],
    );
    let target = inner(2, vec![link(p1, 1, 1, "a", "b"), link(p2, 1, 1, "c", "dd")]);
    let items = Items {
        rows: 0,
        links: 71,
        pins: 0,
        tags: 18,
    };
    check(&base, &target, items);
}
