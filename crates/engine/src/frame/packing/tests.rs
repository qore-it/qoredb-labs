use super::*;
use crate::{Version, VersionId};

fn version(seq: u64, len: usize) -> Transaction {
    let mut seed = 1234u64;
    let mut payload: String = (0..len)
        .map(|_| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (b'a' + (seed >> 32) as u8 % 26) as char
        })
        .collect();
    payload.push_str(&format!(" : {seq} \0🌱"));
    Transaction {
        store_id: StoreId([13; 16]),
        sequence: seq,
        request_id: format!("write-{seq}"),
        events: vec![Version {
            id: VersionId {
                transaction: seq,
                ordinal: 0,
            },
            entity: "order".into(),
            event_time: Some(i64::MIN + seq as i64),
            operation: Operation::Put { payload },
            predecessor: (seq > 1).then_some(VersionId {
                transaction: seq - 1,
                ordinal: 0,
            }),
            prior_live: None,
        }],
    }
}

fn choose(tx: &Transaction, base: Option<&[u8]>) -> Vec<u8> {
    let original = encode(tx, &RuleCompression).unwrap();
    let small = compact_candidate(tx, &original)
        .unwrap()
        .unwrap_or_else(|| original.clone());
    let mut counts = PackWork::default();
    let winner = counts
        .select(FramePacking::Temporal, tx, &original, small.len(), base)
        .unwrap();
    assert_eq!(counts.input_bytes, small.len() as u64);
    if let Some(packed) = winner {
        assert!(packed.len() < small.len());
        let rebuilt = resolve(&packed, tx.store_id, tx.sequence, |_| Ok(base.unwrap())).unwrap();
        let restored = rebuilt.as_deref().unwrap_or(&packed);
        assert_eq!(decode(restored, tx.store_id, tx.sequence).unwrap(), *tx);
        assert_eq!(counts.independent + counts.temporal, 1);
        assert_eq!(declared_size(&packed).unwrap(), canonical_size(tx).unwrap());
        assert!(unpack(&packed).is_err());
        packed
    } else {
        small
    }
}

#[test]
fn dense_and_delta_winners_do_not_create_recursive_dependencies() {
    let mut prior = None;
    for seq in 1..=8 {
        let frame = choose(&version(seq, 4096), prior.as_deref());
        assert_eq!(frame[4], if seq % 2 == 1 { DENSE } else { REFERENCE });
        if frame[4] == REFERENCE {
            assert!(decode(&frame, StoreId([13; 16]), seq).is_err());
            assert_eq!(
                u64::from_be_bytes(frame[9..17].try_into().unwrap()),
                seq - 1
            );
            assert!(
                resolve::<&[u8]>(&frame, StoreId([13; 16]), seq, |_| Err(Error::Corrupt(
                    "no anchor"
                )))
                .is_err()
            );
        }
        prior = Some(frame);
    }
}

#[test]
fn the_dictionary_is_one_exact_predecessor_with_bounded_logical_charge() {
    let current = version(2, 4096);
    let base = choose(&version(1, 4096), None);
    let other = choose(&version(1, 15_000), None);
    assert_eq!(choose(&current, Some(&other))[4], DENSE);
    let over = choose(&version(1, LIMIT), None);
    assert_eq!(choose(&version(2, LIMIT), Some(&over))[4], DENSE);
    let mut changed = current.clone();
    changed.events[0].entity = "other".into();
    assert_eq!(choose(&changed, Some(&base))[4], DENSE);
    let mut restore = current.clone();
    restore.events[0].operation = Operation::Restore {
        payload: current.events[0].operation.payload().unwrap().into(),
    };
    assert_eq!(choose(&restore, Some(&base))[4], DENSE);
    let mut many = current.clone();
    many.events.push(changed.events.remove(0));
    many.events[1].id.ordinal = 1;
    assert_eq!(choose(&many, Some(&base))[4], DENSE);
    let mut tag = version(1, 4096);
    tag.store_id.0[..4].copy_from_slice(&[0x37, 0xa4, 0x30, 0xec]);
    let mut next = current;
    next.store_id = tag.store_id;
    assert_eq!(choose(&next, Some(&choose(&tag, None)))[4], REFERENCE);
}

#[test]
fn rechecksumming_a_malformed_or_concatenated_stream_cannot_bypass_size_checks() {
    let tx = version(1, 4096);
    let stored = choose(&tx, None);
    let len = declared_size(&stored).unwrap();
    let stream = &stored[HEADER..stored.len() - HASH];
    let reject = |b: &[u8], n| {
        assert!(matches!(
            decode(&envelope(DENSE, n, b), tx.store_id, 1),
            Err(Error::Corrupt(_))
        ))
    };
    reject(&[stream, stream].concat(), len);
    reject(&[stream, &[0]].concat(), len);
    reject(&stream[1..], len);
    reject(&stream[..stream.len() - 1], len);
    reject(stream, len - 1);
    reject(stream, MAX_FRAME_BYTES + 1);
    reject(&compress(&vec![42; len + 1], &[]).unwrap(), len);
    let mut bad = stored;
    bad[150] ^= 1;
    assert!(decode(&bad, tx.store_id, 1).is_err());
}

#[test]
fn a_rehashed_reference_cannot_cross_a_key_or_chain_or_use_a_different_base() {
    let parent = version(1, 3072);
    let first = choose(&parent, None);
    let child = version(2, 3072);
    let delta = choose(&child, Some(&first));
    let body = &delta[HEADER..delta.len() - HASH];
    let logical = declared_size(&delta).unwrap();
    let reject = |b: &[u8], base: &[u8], n| {
        let bytes = envelope(REFERENCE, n, b);
        assert!(matches!(
            resolve(&bytes, child.store_id, 2, |_| Ok(base)),
            Err(Error::Corrupt(_))
        ));
    };
    reject(body, &choose(&version(1, 3073), None), logical);
    for index in [0, 7, 8, 39, 40] {
        let mut bad = body.to_vec();
        bad[index] ^= 1;
        reject(&bad, &first, logical);
    }
    reject(&body[..LINK], &first, logical);
    reject(body, &first, LIMIT + 1);
    reject(&[body, &[1]].concat(), &first, logical);
    let mut chain = body.to_vec();
    chain[8..LINK].copy_from_slice(&Sha256::digest(&delta));
    reject(&chain, &delta, logical);
    for field in 0..3 {
        let mut forged = child.clone();
        match field {
            0 => forged.events[0].entity = "alien".into(),
            1 => forged.events[0].predecessor = None,
            _ => {
                forged.events[0].operation = Operation::Restore {
                    payload: child.events[0].operation.payload().unwrap().into(),
                }
            }
        }
        let stream = compress(&compact::encode(&forged), &dictionary(&parent)).unwrap();
        reject(
            &[&body[..LINK], &stream].concat(),
            &first,
            canonical_size(&forged).unwrap(),
        );
    }
}
