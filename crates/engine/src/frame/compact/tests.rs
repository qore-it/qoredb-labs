use super::*;

fn transaction() -> Transaction {
    let previous = VersionId {
        transaction: 1,
        ordinal: 253,
    };
    let operations = [
        Operation::Put {
            payload: "😀\n\0é\\\"".into(),
        },
        Operation::Delete {
            reason: "deleted\n原因".into(),
        },
        Operation::Restore {
            payload: String::new(),
        },
    ];
    Transaction {
        store_id: StoreId([19; 16]),
        sequence: 3,
        request_id: "r".into(),
        events: operations
            .into_iter()
            .enumerate()
            .map(|(n, op)| Version {
                id: VersionId {
                    transaction: 3,
                    ordinal: n as u16,
                },
                entity: format!("e{n}"),
                operation: op,
                event_time: [None, Some(i64::MIN), Some(i64::MAX)][n],
                predecessor: (n != 0).then_some(VersionId {
                    transaction: 2,
                    ordinal: 7,
                }),
                prior_live: (n == 1).then_some(previous),
            })
            .collect(),
    }
}

#[test]
fn every_operation_round_trips_with_the_same_logical_charge() {
    let tx = transaction();
    let original = crate::frame::encode(&tx, &RuleCompression).unwrap();
    let packed = candidate(&tx, &original).unwrap().unwrap();
    assert_eq!(crate::frame::decode(&packed, tx.store_id, 3).unwrap(), tx);
    assert_eq!(
        declared_size(&packed).unwrap(),
        canonical_size(&tx).unwrap()
    );
    assert!(packed.len() < original.len());
    assert!(unpack(&packed).is_err());
    for i in 0..packed.len() {
        let mut bad = packed.clone();
        bad[i] ^= 1;
        assert!(crate::frame::decode(&bad, tx.store_id, 3).is_err());
    }
}

#[test]
fn even_rechecksummed_bad_shapes_are_rejected() {
    let tx = transaction();
    let body = encode(&tx);
    let logical = canonical_size(&tx).unwrap();
    let fails = |b: &[u8], len| {
        assert!(matches!(
            crate::frame::decode(&envelope(CODEC, len, b), tx.store_id, 3),
            Err(Error::Corrupt(_))
        ))
    };
    for i in 0..body.len() {
        fails(&body[..i], logical);
    }
    for (offset, byte) in [
        (0, 0),
        (23, 1),
        (24, 255),
        (26, 255),
        (28, 255),
        (29, 3),
        (29, 32),
        (30, 255),
        (34, 255),
    ] {
        let mut bad = body.clone();
        bad[offset] = byte;
        fails(&bad, logical);
    }
    fails(&body, logical - 1);
    fails(&body, logical + 1);
    let mut extended = body;
    extended.push(0);
    fails(&extended, logical);
}

#[test]
fn compressed_winner_is_not_inflated() {
    let mut tx = transaction();
    tx.events[0].operation = Operation::Put {
        payload: "a".repeat(64 * 1024),
    };
    let compressed = crate::frame::encode(&tx, &RuleCompression).unwrap();
    assert_eq!(compressed[4], 1);
    assert!(candidate(&tx, &compressed).unwrap().is_none());
}
