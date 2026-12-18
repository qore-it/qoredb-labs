use super::*;
use serde_json::json;

const DOMAIN: [u8; 16] = [9; 16];
const EPOCH: u64 = 8;
const HEADER: usize = 73;

fn commit(seed: u8) -> String {
    format!("{seed:02x}").repeat(32)
}

fn put_text(slot: usize, key: u8) -> String {
    let tag = (slot as u8).wrapping_mul(17).wrapping_add(key);
    (0..TEXT)
        .map(|i| char::from(b'a' + ((i as u8).wrapping_add(tag) % 26)))
        .collect()
}

fn write(slot: usize, key: u8, time: i64) -> Value {
    json!({"key": key, "time": time, "edit": {"Put": put_text(slot, key)}})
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

fn pair(slot: usize, verdict: &str, writes: Vec<Value>) -> (Value, Value) {
    let id = 1000 + slot;
    let group = (slot - 1) / 8;
    let through = 10 + group;
    let seed = 1 + group as u8;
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
        "reads": [],
        "spans": [],
        "writes": writes,
        "unique": [],
    });
    let decision = json!({
        "receipt": {"store_id": DOMAIN, "sequence": slot as u64, "events": events},
        "verdict": verdict,
    });
    (input, decision)
}

fn rows() -> Vec<(Value, Value)> {
    let mut out = Vec::with_capacity(512);
    let mut first = pair(1, "Committed", vec![write(1, 5, 7), write(1, 6, 8)]);
    first.0["reads"] = json!([
        read(5, json!("Latest"), None),
        read(6, json!({"Effective": -5}), Some((7, 2, 42))),
    ]);
    first.0["spans"] = json!([[0, 2]]);
    first.0["unique"] = json!([9]);
    out.push(first);
    for (slot, verdict, key, time) in [
        (2usize, "Committed", 5u8, 9i64),
        (3, "Conflict", 5, 10),
        (4, "Committed", 5, 11),
        (5, "Exists", 6, 12),
    ] {
        out.push(pair(slot, verdict, vec![write(slot, key, time)]));
    }
    out.push(pair(6, "ReadOnly", vec![]));
    out.push(pair(7, "Committed", vec![write(7, 6, 13)]));
    out.push(pair(8, "Committed", vec![write(8, 7, 14)]));
    for slot in 9..=512usize {
        let committed = slot % 2 == 0;
        let verdict = if committed { "Committed" } else { "Conflict" };
        let key = 10 + (slot % 40) as u8;
        let time = 100 + slot as i64;
        out.push(pair(slot, verdict, vec![write(slot, key, time)]));
    }
    out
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

fn i32_at(bytes: &[u8], at: usize) -> i32 {
    i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn twice(value: u8) -> u8 {
    (value << 1) ^ if value & 0x80 != 0 { 0x1d } else { 0 }
}

fn systematic(packs: &[Vec<u8>], k: usize) -> Vec<u8> {
    let stripes = packs[0].len() / PAGE;
    let mut image = Vec::with_capacity(stripes * k * PAGE);
    for stripe in 0..stripes {
        for pack in &packs[..k] {
            let at = stripe * PAGE;
            image.extend_from_slice(&pack[at..at + PAGE]);
        }
    }
    image
}

fn mac(key: &[u8; 32], parts: &[&[u8]]) -> [u8; 32] {
    let mut state = Hmac::<Sha256>::new_from_slice(key).unwrap();
    for &part in parts {
        state.update(part);
    }
    let tag = state.finalize();
    let bytes = tag.into_bytes();
    let mut out = [0u8; 32];
    out.copy_from_slice(bytes.as_slice());
    out
}

#[test]
fn overhead_metadata_and_root_pins_match_contract() {
    let rows = rows();
    let out = build(DOMAIN, 2, EPOCH, &rows).unwrap();
    assert_eq!(out.writes, 512);
    assert_eq!(out.meta, 9251);
    assert_eq!(out.packs.len(), 4);
    assert_eq!(out.routes.len(), 12_288);

    let image = systematic(&out.packs, 2);
    let used = out.writes * SECTOR;
    assert_eq!(used + out.meta, 271_395);
    assert_eq!(image.len(), 278_528);
    assert_eq!(out.packs[0].len(), 139_264);

    let mut expected = Vec::new();
    expected.extend_from_slice(&10u64.to_le_bytes());
    expected.extend_from_slice(&[1u8; 32]);
    expected.extend_from_slice(&1001u64.to_le_bytes());
    expected.push(1);
    expected.extend_from_slice(&[2, 1, 1, 2]);
    expected.push(5);
    expected.push(0);
    expected.push(0);
    expected.push(6);
    expected.push(1);
    expected.extend_from_slice(&(-5i64).to_le_bytes());
    expected.push(1);
    expected.extend_from_slice(&7u64.to_le_bytes());
    expected.extend_from_slice(&2u16.to_le_bytes());
    expected.extend_from_slice(&42i64.to_le_bytes());
    expected.extend_from_slice(&[0, 2]);
    expected.push(9);
    for (slot, verdict, writes) in [
        (2u64, 1u8, 1u8),
        (3, 3, 1),
        (4, 1, 1),
        (5, 4, 1),
        (6, 2, 0),
        (7, 1, 1),
        (8, 1, 1),
    ] {
        expected.extend_from_slice(&(1000 + slot).to_le_bytes());
        expected.push(verdict);
        expected.extend_from_slice(&[0, 0, 0, writes]);
    }
    assert_eq!(expected.len(), 179);
    let meta = &image[used..used + out.meta];
    assert_eq!(&meta[..expected.len()], expected.as_slice());
    assert!(image[used + out.meta..].iter().all(|&byte| byte == 0));

    let root = &out.root;
    assert_eq!(root.len(), 521);
    assert_eq!(&root[..8], &b"QDBSEC01"[..]);
    assert_eq!(u64_at(root, 8), EPOCH);
    assert_eq!(&root[16..32], &DOMAIN[..]);
    assert_eq!(root[32], 2);
    assert_eq!(u16_at(root, 33) as usize, rows.len());
    assert_eq!(u16_at(root, 35) as usize, out.writes);
    assert_eq!(u32_at(root, 37) as usize, out.meta);
    let rows_digest = digest(&serde_json::to_vec(&rows).unwrap());
    assert_eq!(&root[41..73], &rows_digest[..]);

    let mut bitmap = [0u8; 32];
    bitmap[0] = 0xE0;
    for key in (10u8..=48).step_by(2) {
        bitmap[(key / 8) as usize] |= 1u8 << (key % 8);
    }
    assert_eq!(&root[73..105], &bitmap[..]);
    let nibbles = &root[105..361];
    assert_eq!(&nibbles[..4], &[0x9A, 0x91, 0x01, 0x99]);
    let mut at = 361;
    for pack in &out.packs {
        assert_eq!(&root[at..at + 32], &digest(pack)[..]);
        at += 32;
    }
    assert_eq!(&root[at..], &digest(&out.routes)[..]);
    assert_eq!(at + 32, root.len());
}

#[test]
fn parity_roles_and_padding_match_width() {
    let rows = rows();
    for (k, packed, pack_len) in [(2usize, 278_528usize, 139_264usize), (3, 282_624, 94_208)] {
        let out = build(DOMAIN, k, EPOCH, &rows).unwrap();
        assert_eq!(out.packs.len(), k + 2);
        for pack in &out.packs {
            assert_eq!(pack.len(), pack_len);
        }
        let image = systematic(&out.packs, k);
        assert_eq!(image.len(), packed);
        let stripes = packed / (k * PAGE);
        for stripe in 0..stripes {
            let base = stripe * PAGE;
            for offset in 0..PAGE {
                let lane0 = image[(stripe * k) * PAGE + offset];
                let lane1 = image[(stripe * k + 1) * PAGE + offset];
                let mut xor = lane0 ^ lane1;
                let mut weighted = lane0 ^ twice(lane1);
                if k == 3 {
                    let lane2 = image[(stripe * k + 2) * PAGE + offset];
                    xor ^= lane2;
                    weighted ^= twice(twice(lane2));
                }
                assert_eq!(out.packs[k][base + offset], xor);
                assert_eq!(out.packs[k + 1][base + offset], weighted);
            }
        }
    }
}

#[test]
fn pins_previous_links_routes_and_macs_are_bound() {
    let rows = rows();
    let out = build(DOMAIN, 2, EPOCH, &rows).unwrap();
    let image = systematic(&out.packs, 2);
    let header = &out.root[..HEADER];
    let key = test_key(DOMAIN);
    let kind = b"v";
    let check_value = |index: usize,
                       slot: u16,
                       ordinal: u8,
                       key_id: u8,
                       time: i32,
                       previous: (u16, u8),
                       text_slot: usize| {
        let sector = &image[index * SECTOR..(index + 1) * SECTOR];
        let body = &sector[..BODY];
        assert_eq!(&body[..TEXT], put_text(text_slot, key_id).as_bytes());
        assert_eq!(body[TEXT], key_id);
        assert_eq!(i32_at(body, TEXT + 1), time);
        assert_eq!(u16_at(body, TEXT + 5), previous.0);
        assert_eq!(body[TEXT + 7], previous.1);
        let slot_bytes = slot.to_le_bytes();
        let ordinal_bytes = [ordinal];
        let expected = mac(
            &key,
            &[header, &kind[..], &slot_bytes[..], &ordinal_bytes[..], body],
        );
        assert_eq!(&sector[BODY..], &expected[..]);
    };
    check_value(0, 1, 0, 5, 7, (0, 0), 1);
    check_value(1, 1, 1, 6, 8, (0, 0), 1);
    check_value(2, 2, 0, 5, 9, (1, 0), 2);
    check_value(3, 3, 0, 5, 10, (0, 0), 3);
    check_value(4, 4, 0, 5, 11, (2, 0), 4);
    check_value(5, 5, 0, 6, 12, (0, 0), 5);
    check_value(6, 7, 0, 6, 13, (1, 1), 7);
    check_value(7, 8, 0, 7, 14, (0, 0), 8);

    let sector5 = &out.routes[..SECTOR];
    assert_eq!(sector5[0], 3);
    for (i, (slot, time)) in [(1u16, 7i32), (2, 9), (4, 11)].into_iter().enumerate() {
        let at = 1 + i * 7;
        assert_eq!(u16_at(sector5, at), slot);
        assert_eq!(sector5[at + 2], 0);
        assert_eq!(i32_at(sector5, at + 3), time);
    }
    assert!(sector5[22..BODY].iter().all(|&byte| byte == 0));
    let route_kind = b"r";
    let key_id = [5u8];
    let expected = mac(
        &key,
        &[header, &route_kind[..], &key_id[..], &sector5[..BODY]],
    );
    assert_eq!(&sector5[BODY..], &expected[..]);

    let sector6 = &out.routes[SECTOR..2 * SECTOR];
    assert_eq!(sector6[0], 2);
    for (i, (slot, ordinal, time)) in [(1u16, 1u8, 8i32), (7, 0, 13)].into_iter().enumerate() {
        let at = 1 + i * 7;
        assert_eq!(u16_at(sector6, at), slot);
        assert_eq!(sector6[at + 2], ordinal);
        assert_eq!(i32_at(sector6, at + 3), time);
    }
    assert!(sector6[15..BODY].iter().all(|&byte| byte == 0));
    let key_id = [6u8];
    let expected = mac(
        &key,
        &[header, &route_kind[..], &key_id[..], &sector6[..BODY]],
    );
    assert_eq!(&sector6[BODY..], &expected[..]);
    assert!(out.routes[23 * SECTOR..].iter().all(|&byte| byte == 0));
}

#[test]
fn invalid_bases_rows_widths_and_text_are_rejected() {
    let rows = rows();
    assert!(build(DOMAIN, 1, EPOCH, &rows).is_err());
    assert!(build(DOMAIN, 4, EPOCH, &rows).is_err());
    let mut short = rows.clone();
    short.truncate(8);
    assert!(build(DOMAIN, 2, EPOCH, &short).is_err());

    let mut mixed_through = rows.clone();
    mixed_through[9].0["base"]["cut"]["through"] = json!(999);
    assert!(build(DOMAIN, 2, EPOCH, &mixed_through).is_err());

    let mut mixed_commitment = rows.clone();
    mixed_commitment[8].0["base"]["cut"]["commitment"] = json!("ff".repeat(32));
    assert!(build(DOMAIN, 2, EPOCH, &mixed_commitment).is_err());

    let mut bad_text = rows.clone();
    bad_text[0].0["writes"][0]["edit"]["Put"] = json!("short");
    assert!(build(DOMAIN, 2, EPOCH, &bad_text).is_err());
}
