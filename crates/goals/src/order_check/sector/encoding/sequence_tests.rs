use super::*;
use serde_json::json;

const DOMAIN: [u8; 16] = [4; 16];
const EPOCH: u64 = 11;
const GENERATION: usize = 1536;
const HEADER: usize = 73;

fn put_text(slot: usize, key: u8) -> String {
    let tag = (slot as u8).wrapping_mul(17).wrapping_add(key);
    (0..TEXT)
        .map(|i| char::from(b'a' + ((i as u8).wrapping_add(tag) % 26)))
        .collect()
}

fn write(slot: usize, key: u8, time: i64) -> Value {
    json!({"key": key, "time": time, "edit": {"Put": put_text(slot, key)}})
}

fn commit(group: usize) -> String {
    let seed = 1 + (group % 250) as u8;
    format!("{seed:02x}").repeat(32)
}

fn pair(slot: usize, verdict: &str, writes: Vec<Value>) -> (Value, Value) {
    let group = (slot - 1) / 8;
    let through = 10 + group as u64;
    let events = if verdict == "Committed" {
        writes.len() as u16
    } else {
        0
    };
    let input = json!({
        "actor": 0,
        "id": 1000 + slot,
        "base": {
            "branch": 0,
            "cut": {
                "domain": DOMAIN,
                "epoch": 1,
                "group": through,
                "through": through,
                "checkpoint": through + 2,
                "commitment": commit(group),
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

fn rows_for(generations: usize) -> Vec<(Value, Value)> {
    let mut rows = Vec::with_capacity(generations * GENERATION);
    for slot in 1..=generations * GENERATION {
        let committed = slot % 2 == 0;
        let verdict = if committed { "Committed" } else { "Conflict" };
        let key = 10 + (slot % 40) as u8;
        let time = 100 + slot as i64;
        rows.push(pair(slot, verdict, vec![write(slot, key, time)]));
    }
    rows
}

fn two_generations() -> Vec<(Value, Value)> {
    let mut rows = rows_for(2);
    rows[1534] = pair(1535, "Committed", vec![write(1535, 51, 800)]);
    rows[1535] = pair(
        1536,
        "Committed",
        vec![write(1536, 50, 900), write(1536, 5, 901)],
    );
    rows[1536] = pair(1537, "Committed", vec![write(1537, 5, 902)]);
    rows[1537] = pair(1538, "Conflict", vec![write(1538, 51, 801)]);
    rows[1538] = pair(1539, "Conflict", vec![write(1539, 52, 903)]);
    rows[1539] = pair(1540, "Committed", vec![write(1540, 51, 904)]);
    rows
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

fn route_for<'a>(routes: &'a [u8], header: &[u8], key: &[u8; 32], key_id: u8) -> Option<&'a [u8]> {
    routes
        .as_chunks::<SECTOR>()
        .0
        .iter()
        .map(|v| v.as_slice())
        .find(|sector| {
            if !sector[..BODY].iter().any(|&byte| byte != 0) {
                return false;
            }
            let expected = mac(key, &[header, &b"r"[..], &[key_id][..], &sector[..BODY]]);
            sector[BODY..] == expected[..]
        })
}

fn bit(bitmap: &[u8], key: u8) -> bool {
    bitmap[(key / 8) as usize] & (1u8 << (key % 8)) != 0
}

#[test]
fn sequence_crosses_prior_links_with_absolute_slots_and_segment_headers() {
    let rows = two_generations();
    let out = sequence(DOMAIN, 2, EPOCH, &rows).unwrap();
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].writes, GENERATION + 1);
    assert_eq!(out[1].writes, GENERATION);
    let key = test_key(DOMAIN);
    let whole_digest = digest(&serde_json::to_vec(&rows).unwrap());

    for (generation, segment_rows) in [&rows[..GENERATION], &rows[GENERATION..]]
        .into_iter()
        .enumerate()
    {
        let expected = &out[generation];
        let root = &expected.root;
        assert_eq!(&root[..8], &b"QDBSEQ01"[..]);
        assert_eq!(u64_at(root, 8), EPOCH);
        assert_eq!(&root[16..32], &DOMAIN[..]);
        assert_eq!(root[32], 2);
        assert_eq!(u16_at(root, 33) as usize, GENERATION);
        assert_eq!(u16_at(root, 35) as usize, expected.writes);
        assert_eq!(u32_at(root, 37) as usize, expected.meta);
        let segment_digest = digest(&serde_json::to_vec(segment_rows).unwrap());
        assert_eq!(&root[41..73], &segment_digest[..]);
        assert_ne!(&root[41..73], &whole_digest[..]);
        assert_eq!(expected.packs.len(), 4);
        let image = systematic(&expected.packs, 2);
        let used = expected.writes * SECTOR;
        assert_eq!(
            image.len(),
            (used + expected.meta).next_multiple_of(2 * PAGE)
        );
        assert!(image[used + expected.meta..].iter().all(|&byte| byte == 0));
    }

    let image1 = systematic(&out[0].packs, 2);
    let meta1 = &image1[out[0].writes * SECTOR..out[0].writes * SECTOR + out[0].meta];
    assert_eq!(u64_at(meta1, 0), 10);
    assert_eq!(&meta1[8..40], &[1u8; 32][..]);

    let image2 = systematic(&out[1].packs, 2);
    let meta2 = &image2[out[1].writes * SECTOR..out[1].writes * SECTOR + out[1].meta];
    assert_eq!(u64_at(meta2, 0), 202);
    assert_eq!(&meta2[8..40], &[193u8; 32][..]);

    let header1 = &out[0].root[..HEADER];
    let record1 = &image1[1536 * SECTOR..1537 * SECTOR];
    let body1 = &record1[..BODY];
    assert_eq!(&body1[..TEXT], put_text(1536, 5).as_bytes());
    assert_eq!(body1[TEXT], 5);
    assert_eq!(i32_at(body1, TEXT + 1), 901);
    assert_eq!(u16_at(body1, TEXT + 5), 0);
    assert_eq!(body1[TEXT + 7], 0);
    let expected1 = mac(
        &key,
        &[
            header1,
            &b"v"[..],
            &1536u16.to_le_bytes()[..],
            &[1u8][..],
            body1,
        ],
    );
    assert_eq!(&record1[BODY..], &expected1[..]);

    let route1 = route_for(&out[0].routes, header1, &key, 5).unwrap();
    assert_eq!(route1[0], 1);
    assert_eq!(u16_at(route1, 1), 1536);
    assert_eq!(route1[3], 1);
    assert_eq!(i32_at(route1, 4), 901);

    let header2 = &out[1].root[..HEADER];
    let record2 = &image2[..SECTOR];
    let body2 = &record2[..BODY];
    assert_eq!(&body2[..TEXT], put_text(1537, 5).as_bytes());
    assert_eq!(body2[TEXT], 5);
    assert_eq!(i32_at(body2, TEXT + 1), 902);
    assert_eq!(u16_at(body2, TEXT + 5), 1536);
    assert_eq!(body2[TEXT + 7], 1);
    let expected2 = mac(
        &key,
        &[
            header2,
            &b"v"[..],
            &1537u16.to_le_bytes()[..],
            &[0u8][..],
            body2,
        ],
    );
    assert_eq!(&record2[BODY..], &expected2[..]);

    let route2 = route_for(&out[1].routes, header2, &key, 5).unwrap();
    assert_eq!(route2[0], 1);
    assert_eq!(u16_at(route2, 1), 1537);
    assert_eq!(route2[3], 0);
    assert_eq!(i32_at(route2, 4), 902);
    assert!(route2[8..BODY].iter().all(|&byte| byte == 0));

    assert!(route_for(&out[1].routes, header2, &key, 50).is_none());
    assert!(route_for(&out[0].routes, header1, &key, 50).is_some());
}

#[test]
fn sequence_second_generation_omits_nonpublishers_from_prior_routes_and_bitmap() {
    let rows = two_generations();
    let out = sequence(DOMAIN, 2, EPOCH, &rows).unwrap();
    let key = test_key(DOMAIN);
    let header2 = &out[1].root[..HEADER];
    let image2 = systematic(&out[1].packs, 2);

    let conflict51 = &image2[SECTOR..2 * SECTOR];
    let body51 = &conflict51[..BODY];
    assert_eq!(body51[TEXT], 51);
    assert_eq!(i32_at(body51, TEXT + 1), 801);
    assert_eq!(u16_at(body51, TEXT + 5), 0);
    assert_eq!(body51[TEXT + 7], 0);
    let expected51 = mac(
        &key,
        &[
            header2,
            &b"v"[..],
            &1538u16.to_le_bytes()[..],
            &[0u8][..],
            body51,
        ],
    );
    assert_eq!(&conflict51[BODY..], &expected51[..]);

    let conflict52 = &image2[2 * SECTOR..3 * SECTOR];
    let body52 = &conflict52[..BODY];
    assert_eq!(body52[TEXT], 52);
    assert_eq!(i32_at(body52, TEXT + 1), 903);
    assert_eq!(u16_at(body52, TEXT + 5), 0);
    assert_eq!(body52[TEXT + 7], 0);
    let expected52 = mac(
        &key,
        &[
            header2,
            &b"v"[..],
            &1539u16.to_le_bytes()[..],
            &[0u8][..],
            body52,
        ],
    );
    assert_eq!(&conflict52[BODY..], &expected52[..]);

    let commit51 = &image2[3 * SECTOR..4 * SECTOR];
    let body = &commit51[..BODY];
    assert_eq!(body[TEXT], 51);
    assert_eq!(i32_at(body, TEXT + 1), 904);
    assert_eq!(u16_at(body, TEXT + 5), 1535);
    assert_eq!(body[TEXT + 7], 0);
    let expected = mac(
        &key,
        &[
            header2,
            &b"v"[..],
            &1540u16.to_le_bytes()[..],
            &[0u8][..],
            body,
        ],
    );
    assert_eq!(&commit51[BODY..], &expected[..]);

    let route51 = route_for(&out[1].routes, header2, &key, 51).unwrap();
    assert_eq!(route51[0], 1);
    assert_eq!(u16_at(route51, 1), 1540);
    assert_eq!(route51[3], 0);
    assert_eq!(i32_at(route51, 4), 904);
    assert!(route_for(&out[1].routes, header2, &key, 52).is_none());

    let bitmap1 = &out[0].root[HEADER..HEADER + 32];
    let bitmap2 = &out[1].root[HEADER..HEADER + 32];
    assert!(bit(bitmap1, 5) && bit(bitmap1, 50) && bit(bitmap1, 51));
    assert!(bit(bitmap2, 5) && bit(bitmap2, 51));
    assert!(!bit(bitmap2, 50) && !bit(bitmap2, 52));
}

#[test]
fn sequence_rejects_invalid_generation_counts_and_widths() {
    let rows = rows_for(1);
    assert_eq!(sequence(DOMAIN, 2, EPOCH, &rows).unwrap().len(), 1);
    assert!(sequence(DOMAIN, 2, EPOCH, &[]).is_err());
    assert!(sequence(DOMAIN, 2, EPOCH, &rows[..512]).is_err());
    assert!(sequence(DOMAIN, 1, EPOCH, &rows).is_err());
    assert!(sequence(DOMAIN, 4, EPOCH, &rows).is_err());
    let mut partial = rows_for(2);
    partial.truncate(GENERATION + 3);
    assert!(sequence(DOMAIN, 2, EPOCH, &partial).is_err());
    let mut too_many = rows_for(8);
    too_many.extend(rows_for(1));
    assert!(sequence(DOMAIN, 2, EPOCH, &too_many).is_err());
}
