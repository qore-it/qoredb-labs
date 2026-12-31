use super::super::super::INDEX_BANK_BYTES;
use super::super::super::{Blob, Error, Lane};
use super::super::{Link, MAX_CHILDREN, MAX_HEIGHT, MAX_KEY, MAX_ROWS, MAX_VALUE, Node, Row};
use super::{MAX_ENCODED, decode, encode};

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

fn leaf(rows: Vec<(Vec<u8>, Vec<u8>)>) -> Node {
    let lo = rows[0].0.clone();
    let hi = rows[rows.len() - 1].0.clone();
    let count = rows.len() as u64;
    Node {
        level: 1,
        count,
        lo,
        hi,
        rows: rows.into_iter().map(|(k, v)| Row { k, v }).collect(),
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

fn roundtrip(node: &Node) -> Vec<u8> {
    let first = encode(node).expect("encode");
    let second = encode(node).expect("encode again");
    assert_eq!(first, second);
    let decoded = decode(&first).expect("decode");
    assert_eq!(&decoded, node);
    assert_eq!(encode(&decoded).expect("reencode"), first);
    first
}

fn rejected(raw: &[u8]) {
    assert!(
        matches!(decode(raw), Err(Error::Corrupt(_))),
        "expected corrupt rejection"
    );
}

fn put_u16(raw: &mut [u8], at: usize, value: u16) {
    raw[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(raw: &mut [u8], at: usize, value: u32) {
    raw[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u64(raw: &mut [u8], at: usize, value: u64) {
    raw[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

#[test]
fn stable_frame_small_bytes_and_derived_fields() {
    let node = leaf(vec![(vec![1], vec![2])]);
    let raw = roundtrip(&node);
    let mut expected = Vec::new();
    expected.extend_from_slice(b"QDBWEFTP");
    expected.extend_from_slice(&1u16.to_le_bytes());
    expected.extend_from_slice(&1u32.to_le_bytes());
    expected.extend_from_slice(&1u16.to_le_bytes());
    expected.extend_from_slice(&1u16.to_le_bytes());
    expected.extend_from_slice(&1u16.to_le_bytes());
    expected.extend_from_slice(&[1, 2]);
    assert_eq!(raw, expected);
    assert_eq!(raw.len(), 22);

    let tiny = leaf(vec![(Vec::new(), Vec::new())]);
    let raw = roundtrip(&tiny);
    assert_eq!(raw.len(), 20);
    let decoded = decode(&raw).expect("decode tiny");
    assert_eq!(decoded.count, 1);
    assert_eq!(decoded.lo, Vec::<u8>::new());
    assert_eq!(decoded.hi, Vec::<u8>::new());

    let two = leaf(vec![
        (b"a".to_vec(), b"1".to_vec()),
        (b"c".to_vec(), b"2".to_vec()),
    ]);
    let decoded = decode(&roundtrip(&two)).expect("decode two");
    assert_eq!(decoded.count, 2);
    assert_eq!(decoded.lo, b"a");
    assert_eq!(decoded.hi, b"c");
}

#[test]
fn maximum_leaf_and_inner_roundtrip() {
    let rows: Vec<_> = (0..MAX_ROWS as u8)
        .map(|index| {
            let mut key = vec![index];
            key.resize(MAX_KEY, b'k');
            (key, vec![b'v'; MAX_VALUE])
        })
        .collect();
    let node = leaf(rows);
    let raw = roundtrip(&node);
    assert_eq!(raw.len(), 16 + MAX_ROWS * (4 + MAX_KEY + MAX_VALUE));
    assert!(raw.len() <= MAX_ENCODED);

    let links: Vec<_> = (0..MAX_CHILDREN as u8)
        .map(|index| {
            let mut lo = vec![index];
            lo.resize(MAX_KEY, 0);
            let mut hi = vec![index];
            hi.resize(MAX_KEY, 0xff);
            Link {
                pin: blob(
                    u64::MAX - u64::from(index),
                    u64::MAX - u64::from(index),
                    INDEX_BANK_BYTES - u64::from(index),
                ),
                level: 1,
                count: u64::from(index) + 1,
                lo,
                hi,
            }
        })
        .collect();
    let node = inner(2, links.clone());
    let raw = roundtrip(&node);
    assert_eq!(raw.len(), 16 + MAX_CHILDREN * (68 + 2 * MAX_KEY));
    assert!(raw.len() <= MAX_ENCODED);
    let decoded = decode(&raw).expect("decode max inner");
    assert_eq!(decoded.children, links);
    assert_eq!(decoded.count, (1..=MAX_CHILDREN as u64).sum::<u64>());
    assert_eq!(decoded.lo, links[0].lo);
    assert_eq!(decoded.hi, links[MAX_CHILDREN - 1].hi);
}

#[test]
fn higher_level_roundtrip_and_link_metadata() {
    let mut first = link(3, 2, 2, b"a", b"b");
    let digest = "0123456789abcdef".repeat(4);
    first.pin.digest = digest.clone();
    let node = inner(3, vec![first, link(4, 2, 2, b"c", b"d")]);
    let raw = roundtrip(&node);
    let raw_digest = [
        0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd,
        0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab,
        0xcd, 0xef,
    ];
    assert_eq!(&raw[36..68], &raw_digest);
    let decoded = decode(&raw).expect("decode level three");
    assert_eq!(decoded.level, 3);
    assert_eq!(decoded.count, 4);
    assert_eq!(decoded.lo, b"a");
    assert_eq!(decoded.hi, b"d");
    assert_eq!(decoded.children[0].pin.digest, digest);
}

#[test]
fn wrong_fields_and_malformed_bytes_rejected() {
    let node = leaf(vec![(b"k".to_vec(), b"v".to_vec())]);
    let raw = roundtrip(&node);
    let mut bad = raw.clone();
    bad[0] ^= 0x20;
    rejected(&bad);
    for version in [0u16, 2, u16::MAX] {
        let mut bad = raw.clone();
        put_u16(&mut bad, 8, version);
        rejected(&bad);
    }
    for level in [0u32, MAX_HEIGHT + 1, 2] {
        let mut bad = raw.clone();
        put_u32(&mut bad, 10, level);
        rejected(&bad);
    }
    for count in [0u16, 2, MAX_ROWS as u16 + 1, u16::MAX] {
        let mut bad = raw.clone();
        put_u16(&mut bad, 14, count);
        rejected(&bad);
    }
    for key_len in [MAX_KEY as u16 + 1, u16::MAX] {
        let mut bad = raw.clone();
        put_u16(&mut bad, 16, key_len);
        rejected(&bad);
    }
    for val_len in [MAX_VALUE as u16 + 1, u16::MAX] {
        let mut bad = raw.clone();
        put_u16(&mut bad, 18, val_len);
        rejected(&bad);
    }
    let mut trailing = raw.clone();
    trailing.push(0);
    rejected(&trailing);
    for len in 0..raw.len() {
        rejected(&raw[..len]);
    }
    rejected(&[]);
    rejected(&[0u8; 32]);
    rejected(&vec![0u8; MAX_ENCODED + 1]);
    let mut huge_count = raw[..14].to_vec();
    huge_count.extend_from_slice(&u16::MAX.to_le_bytes());
    rejected(&huge_count);
    let mut huge_inner = raw[..10].to_vec();
    huge_inner.extend_from_slice(&2u32.to_le_bytes());
    huge_inner.extend_from_slice(&u16::MAX.to_le_bytes());
    rejected(&huge_inner);

    let two = leaf(vec![
        (b"a".to_vec(), b"1".to_vec()),
        (b"b".to_vec(), b"2".to_vec()),
    ]);
    let raw = roundtrip(&two);
    let mut swapped = raw.clone();
    swapped.swap(20, 26);
    rejected(&swapped);
    let mut duplicate = raw.clone();
    duplicate[26] = b'a';
    rejected(&duplicate);
    let mut wrong_shape = raw.clone();
    put_u32(&mut wrong_shape, 10, 2);
    rejected(&wrong_shape);
}

#[test]
fn inner_links_and_corruption_rejected() {
    let node = inner(
        2,
        vec![link(1, 1, 1, b"a", b"b"), link(2, 1, 1, b"c", b"d")],
    );
    let raw = roundtrip(&node);
    for offset in [84usize, 85, 154] {
        let mut bad = raw.clone();
        bad[offset] = if offset == 154 { b'a' } else { b'z' };
        rejected(&bad);
    }
    for (at, value) in [(68usize, 0u32), (68, 2)] {
        let mut bad = raw.clone();
        put_u32(&mut bad, at, value);
        rejected(&bad);
    }
    let mut zero_count = raw.clone();
    put_u64(&mut zero_count, 72, 0);
    rejected(&zero_count);
    for at in [80usize, 82] {
        let mut bad = raw.clone();
        put_u16(&mut bad, at, MAX_KEY as u16 + 1);
        rejected(&bad);
    }
    let mut missing_generation = raw.clone();
    put_u64(&mut missing_generation, 16, 0);
    rejected(&missing_generation);
    for value in [0, INDEX_BANK_BYTES as u32 + 1, 55, u32::MAX] {
        let mut bad = raw.clone();
        put_u32(&mut bad, 32, value);
        rejected(&bad);
    }
    let mut overflow = raw.clone();
    put_u64(&mut overflow, 72, u64::MAX);
    put_u64(&mut overflow, 142, u64::MAX);
    rejected(&overflow);
    for len in 0..raw.len() {
        rejected(&raw[..len]);
    }
    let mut trailing = raw;
    trailing.push(0);
    rejected(&trailing);
}

#[test]
fn encode_rejects_invalid_nodes_and_child_limits() {
    let valid = leaf(vec![(b"a".to_vec(), b"1".to_vec())]);
    let mut node = valid.clone();
    node.level = 0;
    assert!(encode(&node).is_err());
    node.level = MAX_HEIGHT + 1;
    assert!(encode(&node).is_err());

    let empty = Node {
        level: 1,
        count: 0,
        lo: Vec::new(),
        hi: Vec::new(),
        rows: Vec::new(),
        children: Vec::new(),
    };
    assert!(encode(&empty).is_err());

    let many: Vec<_> = (0..=MAX_ROWS as u8)
        .map(|index| (vec![index], vec![1]))
        .collect();
    assert!(encode(&leaf(many)).is_err());
    assert!(
        encode(&leaf(vec![
            (b"b".to_vec(), b"1".to_vec()),
            (b"a".to_vec(), b"2".to_vec()),
        ]))
        .is_err()
    );
    assert!(
        encode(&leaf(vec![
            (b"a".to_vec(), b"1".to_vec()),
            (b"a".to_vec(), b"2".to_vec()),
        ]))
        .is_err()
    );
    assert!(encode(&leaf(vec![(vec![b'a'; MAX_KEY + 1], vec![1])])).is_err());
    assert!(encode(&leaf(vec![(b"a".to_vec(), vec![b'v'; MAX_VALUE + 1])])).is_err());

    let mut leaf_children = valid.clone();
    leaf_children.children.push(link(1, 1, 1, b"a", b"a"));
    assert!(encode(&leaf_children).is_err());

    let good = inner(
        2,
        vec![link(1, 1, 1, b"a", b"b"), link(2, 1, 2, b"c", b"d")],
    );
    roundtrip(&good);
    let mut inner_rows = good.clone();
    inner_rows.rows.push(Row {
        k: Vec::new(),
        v: Vec::new(),
    });
    assert!(encode(&inner_rows).is_err());

    let mut one = inner(2, vec![link(1, 1, 1, b"a", b"b")]);
    one.count = 2;
    assert!(encode(&one).is_err());

    let many_links: Vec<_> = (0..=MAX_CHILDREN as u8)
        .map(|index| {
            let lo = vec![index];
            link(u64::from(index) + 1, 1, 1, &lo, &lo)
        })
        .collect();
    assert!(encode(&inner(2, many_links)).is_err());

    let mut wrong_lane = good.clone();
    wrong_lane.children[0].pin.lane = Lane::Hot;
    assert!(encode(&wrong_lane).is_err());
    let mut wrong_level = good.clone();
    wrong_level.children[0].level = 2;
    assert!(encode(&wrong_level).is_err());
    let mut low_count = good.clone();
    low_count.children[0].count = 0;
    assert!(encode(&low_count).is_err());
    let mut bad_bounds = good.clone();
    bad_bounds.children[0].lo = b"z".to_vec();
    assert!(encode(&bad_bounds).is_err());
    let mut fence = good.clone();
    fence.children[0].hi = b"z".to_vec();
    assert!(encode(&fence).is_err());
    let mut count_mismatch = good.clone();
    count_mismatch.count += 1;
    assert!(encode(&count_mismatch).is_err());
    let mut bounds_mismatch = good.clone();
    bounds_mismatch.lo = b"0".to_vec();
    assert!(encode(&bounds_mismatch).is_err());
    let mut child_key = good.clone();
    child_key.children[0].lo = vec![b'a'; MAX_KEY + 1];
    assert!(encode(&child_key).is_err());

    let mutations: [fn(&mut Link); 7] = [
        |link| link.pin.revision = 0,
        |link| link.pin.bytes = 0,
        |link| link.pin.bytes = u64::MAX,
        |link| link.pin.bytes = INDEX_BANK_BYTES + 1,
        |link| link.pin.digest = "ab".repeat(32).to_ascii_uppercase(),
        |link| {
            link.pin.digest.pop();
        },
        |link| link.pin.digest.replace_range(0..1, "g"),
    ];
    for mutate in mutations {
        let mut bad = good.clone();
        mutate(&mut bad.children[0]);
        assert!(encode(&bad).is_err());
    }

    let overflow = Node {
        level: 2,
        count: u64::MAX,
        lo: b"a".to_vec(),
        hi: b"d".to_vec(),
        rows: Vec::new(),
        children: vec![
            Link {
                pin: blob(1, 9, 128),
                level: 1,
                count: u64::MAX,
                lo: b"a".to_vec(),
                hi: b"b".to_vec(),
            },
            Link {
                pin: blob(2, 9, 128),
                level: 1,
                count: u64::MAX,
                lo: b"c".to_vec(),
                hi: b"d".to_vec(),
            },
        ],
    };
    assert!(matches!(encode(&overflow), Err(Error::Limit(_))));
}
