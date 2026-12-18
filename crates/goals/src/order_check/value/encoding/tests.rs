use super::*;
use serde_json::json;

const DOMAIN: [u8; 16] = [7; 16];

fn commit(seed: u8) -> String {
    format!("{seed:02x}").repeat(32)
}

fn put_text(seed: u8, key: u8) -> String {
    let tag = seed.wrapping_mul(29).wrapping_add(key);
    (0..VALUE)
        .map(|i| char::from(b'a' + ((i as u8).wrapping_add(tag) % 26)))
        .collect()
}

fn write(key: u8, time: i64, seed: u8) -> Value {
    json!({
        "key": key,
        "time": time,
        "edit": {"Put": put_text(seed, key)},
    })
}

fn read(key: u8, select: Value, seen: Option<(u64, u16, i64)>) -> Value {
    let seen = match seen {
        None => Value::Null,
        Some((transaction, ordinal, time)) => {
            json!([{"transaction": transaction, "ordinal": ordinal}, time])
        }
    };
    json!({"key": key, "select": select, "seen": seen})
}

fn pair(
    id: u64,
    (through, seed): (u64, u8),
    verdict: &str,
    reads: Vec<Value>,
    spans: Vec<[u8; 2]>,
    unique: Vec<u8>,
    writes: Vec<Value>,
) -> (Value, Value) {
    let events = if verdict == "Committed" {
        writes.len() as u16
    } else {
        0
    };
    let input = json!({
        "actor": 0,
        "id": id,
        "base": {
            "branch": 0,
            "cut": {
                "domain": DOMAIN,
                "epoch": 1,
                "group": through,
                "through": through,
                "checkpoint": through + 2,
                "commitment": commit(seed),
            },
            "policy": 0,
        },
        "reads": reads,
        "spans": spans,
        "unique": unique,
        "writes": writes,
    });
    let decision = json!({
        "receipt": {"store_id": DOMAIN, "sequence": through + 1, "events": events},
        "verdict": verdict,
    });
    (input, decision)
}

fn twice(value: u8) -> u8 {
    (value << 1) ^ if value & 0x80 != 0 { 0x1d } else { 0 }
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap())
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

#[test]
fn metadata_values_prior_and_layout_placement_match_the_contract() {
    let rows = vec![
        pair(
            100,
            (3, 0x11),
            "Conflict",
            vec![read(5, json!({"Effective": 20}), None)],
            vec![[0, 2]],
            vec![9],
            vec![write(1, 10, 0x11), write(2, 20, 0x11)],
        ),
        pair(
            101,
            (4, 0x22),
            "Committed",
            vec![
                read(6, json!("Latest"), Some((7, 1, 10))),
                read(7, json!({"Effective": -5}), None),
            ],
            vec![[0, 2], [2, 1]],
            vec![8],
            vec![write(1, 30, 0x22), write(3, 40, 0x22)],
        ),
    ];
    let mut expected_meta = Vec::new();
    expected_meta.extend_from_slice(&100u64.to_le_bytes());
    expected_meta.extend_from_slice(&3u64.to_le_bytes());
    expected_meta.extend_from_slice(&[0x11u8; 32]);
    expected_meta.push(3);
    expected_meta.extend_from_slice(&[1, 1, 1, 2]);
    expected_meta.push(5);
    expected_meta.push(1);
    expected_meta.extend_from_slice(&20i64.to_le_bytes());
    expected_meta.push(0);
    expected_meta.extend_from_slice(&[0, 2]);
    expected_meta.push(9);
    for (key, time) in [(1u8, 10i64), (2, 20)] {
        expected_meta.push(key);
        expected_meta.extend_from_slice(&time.to_le_bytes());
        expected_meta.extend_from_slice(&0u64.to_le_bytes());
        expected_meta.extend_from_slice(&0u16.to_le_bytes());
    }
    expected_meta.extend_from_slice(&101u64.to_le_bytes());
    expected_meta.extend_from_slice(&4u64.to_le_bytes());
    expected_meta.extend_from_slice(&[0x22u8; 32]);
    expected_meta.push(1);
    expected_meta.extend_from_slice(&[2, 2, 1, 2]);
    expected_meta.push(6);
    expected_meta.push(0);
    expected_meta.push(1);
    expected_meta.extend_from_slice(&7u64.to_le_bytes());
    expected_meta.extend_from_slice(&1u16.to_le_bytes());
    expected_meta.extend_from_slice(&10i64.to_le_bytes());
    expected_meta.push(7);
    expected_meta.push(1);
    expected_meta.extend_from_slice(&(-5i64).to_le_bytes());
    expected_meta.push(0);
    expected_meta.extend_from_slice(&[0, 2, 2, 1]);
    expected_meta.push(8);
    for (key, time) in [(1u8, 30i64), (3, 40)] {
        expected_meta.push(key);
        expected_meta.extend_from_slice(&time.to_le_bytes());
        expected_meta.extend_from_slice(&0u64.to_le_bytes());
        expected_meta.extend_from_slice(&0u16.to_le_bytes());
    }
    let texts = [
        put_text(0x11, 1),
        put_text(0x11, 2),
        put_text(0x22, 1),
        put_text(0x22, 3),
    ];
    let mut values = Vec::new();
    for text in &texts {
        values.extend_from_slice(text.as_bytes());
    }
    assert_eq!(values.len(), 4 * VALUE);

    let mut prior = BTreeMap::new();
    let aligned = encode(DOMAIN, 8, Layout::Aligned, 1, 5, &rows, &mut prior).unwrap();
    assert_eq!(aligned.metadata, expected_meta.len());
    assert_eq!(aligned.writes, 4);
    assert_eq!(aligned.committed, vec![(7, 2, 2)]);
    assert_eq!(aligned.bytes, 2 * PAGE);
    assert_eq!(aligned.root[32], 1);
    assert_eq!(aligned.root.len(), 90 + 3 * (32 + 2 * 32));
    assert_eq!(aligned.packs.len(), 3);
    let image = &aligned.packs[0];
    for pack in &aligned.packs {
        assert_eq!(pack.as_slice(), image.as_slice());
    }
    for (slot, text) in texts.iter().enumerate() {
        let at = slot * VALUE;
        assert_eq!(&image[at..at + VALUE], text.as_bytes());
    }
    assert!(image[4 * VALUE..PAGE].iter().all(|&byte| byte == 0));
    assert_eq!(
        &image[PAGE..PAGE + expected_meta.len()],
        expected_meta.as_slice()
    );
    assert!(
        image[PAGE + expected_meta.len()..]
            .iter()
            .all(|&byte| byte == 0)
    );
    assert_eq!(prior.len(), 2);
    assert_eq!(prior.get(&1), Some(&(7, 0)));
    assert_eq!(prior.get(&3), Some(&(7, 1)));
    assert_eq!(prior.get(&2), None);

    let mut prior = BTreeMap::new();
    let dense = encode(DOMAIN, 8, Layout::Dense, 1, 5, &rows, &mut prior).unwrap();
    assert_eq!(dense.metadata, expected_meta.len());
    assert_eq!(dense.bytes, 2 * PAGE);
    assert_eq!(dense.root[32], 0);
    let image = &dense.packs[0];
    assert_eq!(&image[..values.len()], values.as_slice());
    assert!(image[values.len()..PAGE].iter().all(|&byte| byte == 0));
    assert_eq!(
        &image[PAGE..PAGE + expected_meta.len()],
        expected_meta.as_slice()
    );
    assert!(
        image[PAGE + expected_meta.len()..]
            .iter()
            .all(|&byte| byte == 0)
    );

    let mut prior = BTreeMap::new();
    let slack = encode(DOMAIN, 8, Layout::Slack, 1, 5, &rows, &mut prior).unwrap();
    assert_eq!(slack.metadata, expected_meta.len());
    assert!(expected_meta.len() <= TAIL);
    assert_eq!(slack.bytes, PAGE);
    assert_eq!(slack.root[32], 2);
    let image = &slack.packs[0];
    for (slot, text) in texts.iter().enumerate() {
        let at = slot * VALUE;
        assert_eq!(&image[at..at + VALUE], text.as_bytes());
    }
    assert!(image[4 * VALUE..PAGE - TAIL].iter().all(|&byte| byte == 0));
    assert_eq!(
        &image[PAGE - TAIL..PAGE - TAIL + expected_meta.len()],
        expected_meta.as_slice()
    );
    assert!(
        image[PAGE - TAIL + expected_meta.len()..]
            .iter()
            .all(|&byte| byte == 0)
    );
}

#[test]
fn prior_tracks_committed_predecessors_across_calls_only() {
    let mut prior = BTreeMap::new();
    let first_round = vec![
        pair(
            200,
            (0, 1),
            "Conflict",
            vec![],
            vec![],
            vec![],
            vec![write(1, 10, 1)],
        ),
        pair(
            201,
            (1, 2),
            "Committed",
            vec![],
            vec![],
            vec![],
            vec![write(2, 20, 2)],
        ),
    ];
    let one = encode(DOMAIN, 9, Layout::Dense, 1, 0, &first_round, &mut prior).unwrap();
    assert_eq!(one.committed, vec![(2, 1, 1)]);
    assert_eq!(prior.get(&2), Some(&(2, 0)));
    assert_eq!(prior.get(&1), None);

    let second_round = vec![pair(
        202,
        (2, 3),
        "Committed",
        vec![],
        vec![],
        vec![],
        vec![write(1, 30, 3), write(2, 40, 3)],
    )];
    let two = encode(DOMAIN, 9, Layout::Dense, 1, 2, &second_round, &mut prior).unwrap();
    assert_eq!(two.committed, vec![(3, 0, 2)]);
    assert_eq!(two.metadata, 53 + 2 * 19);
    let image = &two.packs[0];
    let meta = &image[PAGE..PAGE + two.metadata];
    let first_write = 53;
    assert_eq!(meta[first_write], 1);
    assert_eq!(u64_at(meta, first_write + 9), 0);
    assert_eq!(u16_at(meta, first_write + 17), 0);
    let second_write = first_write + 19;
    assert_eq!(meta[second_write], 2);
    assert_eq!(u64_at(meta, second_write + 9), 2);
    assert_eq!(u16_at(meta, second_write + 17), 0);
    assert_eq!(prior.get(&1), Some(&(3, 0)));
    assert_eq!(prior.get(&2), Some(&(3, 1)));
}

#[test]
fn slack_metadata_overflow_starts_at_a_fresh_page() {
    let rows: Vec<_> = (0..8u8)
        .map(|i| {
            pair(
                300 + u64::from(i),
                (u64::from(i), i),
                "Conflict",
                vec![],
                vec![],
                vec![],
                vec![write(i, 10, i)],
            )
        })
        .collect();
    let mut prior = BTreeMap::new();
    let out = encode(DOMAIN, 9, Layout::Slack, 1, 0, &rows, &mut prior).unwrap();
    assert_eq!(out.writes, 8);
    assert!(out.committed.is_empty());
    assert!(prior.is_empty());
    assert_eq!(out.metadata, 8 * (53 + 19));
    assert_eq!(out.bytes, 2 * PAGE);
    let image = &out.packs[0];
    for slot in 0..8u8 {
        let text = put_text(slot, slot);
        let at = usize::from(slot) * VALUE;
        assert_eq!(&image[at..at + VALUE], text.as_bytes());
    }
    let mut expected = Vec::new();
    for i in 0..8u8 {
        expected.extend_from_slice(&(300 + u64::from(i)).to_le_bytes());
        expected.extend_from_slice(&u64::from(i).to_le_bytes());
        expected.extend_from_slice(&[i; 32]);
        expected.push(3);
        expected.extend_from_slice(&[0, 0, 0, 1]);
        expected.push(i);
        expected.extend_from_slice(&10i64.to_le_bytes());
        expected.extend_from_slice(&0u64.to_le_bytes());
        expected.extend_from_slice(&0u16.to_le_bytes());
    }
    assert_eq!(expected.len(), out.metadata);
    assert_eq!(&image[PAGE - TAIL..PAGE], &expected[..TAIL]);
    let overflow = expected.len() - TAIL;
    assert_eq!(&image[PAGE..PAGE + overflow], &expected[TAIL..]);
    assert!(image[PAGE + overflow..].iter().all(|&byte| byte == 0));
}

#[test]
fn four_width_roles_apply_missing_lane_and_galois_weights_and_root_hashes() {
    let rows: Vec<_> = (0..3u8)
        .map(|r| {
            let writes: Vec<Value> = (0..4u8)
                .map(|w| write(r * 4 + w, 10 + i64::from(w), 0x40 + r))
                .collect();
            pair(
                400 + u64::from(r),
                (10 + u64::from(r), 0x40 + r),
                "Committed",
                vec![],
                vec![],
                vec![],
                writes,
            )
        })
        .collect();
    let mut check = BTreeMap::new();
    let reference = encode(DOMAIN, 10, Layout::Dense, 1, 10, &rows, &mut check).unwrap();
    let image = &reference.packs[0];
    let mut prior = BTreeMap::new();
    let out = encode(DOMAIN, 10, Layout::Dense, 4, 10, &rows, &mut prior).unwrap();
    assert_eq!(out.writes, 12);
    assert_eq!(out.metadata, 3 * (53 + 4 * 19));
    assert_eq!(out.committed, vec![(11, 0, 4), (12, 4, 4), (13, 8, 4)]);
    assert_eq!(out.bytes, reference.bytes);
    assert_eq!(out.bytes, 3 * PAGE);
    assert_eq!(image.len(), 3 * PAGE);
    assert_eq!(out.packs.len(), 6);
    for role in 0..3 {
        assert_eq!(out.packs[role].len(), PAGE);
        assert_eq!(
            out.packs[role].as_slice(),
            &image[role * PAGE..(role + 1) * PAGE]
        );
    }
    assert!(out.packs[3].iter().all(|&byte| byte == 0));
    for offset in 0..PAGE {
        let lanes = [
            image[offset],
            image[PAGE + offset],
            image[2 * PAGE + offset],
            0u8,
        ];
        let xor = lanes[0] ^ lanes[1] ^ lanes[2] ^ lanes[3];
        assert_eq!(out.packs[4][offset], xor);
        let weighted =
            lanes[0] ^ twice(lanes[1]) ^ twice(twice(lanes[2])) ^ twice(twice(twice(lanes[3])));
        assert_eq!(out.packs[5][offset], weighted);
    }
    let root = &out.root;
    assert_eq!(&root[..8], &b"QDBVAL01"[..]);
    assert_eq!(u64_at(root, 8), 10);
    assert_eq!(&root[16..32], &DOMAIN[..]);
    assert_eq!(root[32], 0);
    assert_eq!(root[33], 4);
    assert_eq!(u64_at(root, 34), 10);
    assert_eq!(u32_at(root, 42) as usize, rows.len());
    assert_eq!(u32_at(root, 46) as usize, 12);
    assert_eq!(u32_at(root, 50) as usize, out.metadata);
    assert_eq!(u32_at(root, 54) as usize, out.bytes);
    let rows_digest = digest(&serde_json::to_vec(&rows).unwrap());
    assert_eq!(&root[58..90], &rows_digest[..]);
    let mut at = 90;
    for pack in &out.packs {
        assert_eq!(&root[at..at + 32], &digest(pack)[..]);
        at += 32;
        for page in pack.as_chunks::<PAGE>().0 {
            assert_eq!(&root[at..at + 32], &digest(page)[..]);
            at += 32;
        }
    }
    assert_eq!(at, root.len());
    assert_eq!(root.len(), 90 + 6 * (32 + 32));
}

#[test]
fn wrong_put_length_rejects_without_changing_prior() {
    let mut prior = BTreeMap::new();
    prior.insert(4, (9u64, 2u16));
    let bad_write = json!({
        "key": 4,
        "time": 10,
        "edit": {"Put": "too short"},
    });
    let rows = vec![pair(
        500,
        (0, 1),
        "Committed",
        vec![],
        vec![],
        vec![],
        vec![bad_write],
    )];
    assert!(encode(DOMAIN, 11, Layout::Dense, 1, 0, &rows, &mut prior).is_err());
    assert_eq!(prior.len(), 1);
    assert_eq!(prior.get(&4), Some(&(9, 2)));
}
