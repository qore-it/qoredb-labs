//! Reconstruct the public QTF1 and single-position QPR1 bytes without the engine.
use super::{Object, RANGES, ensure};
use crate::bench_server::protocol::{Operation, Version, VersionId};
use qoredb_goals::GoalError;
use serde::Serialize;
use sha2::{Digest, Sha256};

pub(crate) fn entity(n: u64) -> String {
    format!("/placement/o{n}")
}

pub(crate) fn payload(n: u64) -> String {
    let mut state = 0x9e37_79b9_7f4a_7c15u64 ^ n.wrapping_mul(0x2545_f491);
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let length = 120 + (next() % 480) as usize;
    (0..length)
        .map(|i| char::from(b'a' + ((next() >> (i % 24)) % 26) as u8))
        .collect()
}

#[derive(Serialize)]
struct Transaction {
    store_id: [u8; 16],
    sequence: u64,
    request_id: String,
    events: [Version; 1],
}

pub(crate) fn objects(store_id: [u8; 16]) -> Result<Vec<Object>, GoalError> {
    let mut cumulative = 0;
    (1..=RANGES)
        .map(|n| {
            let body = serde_json::to_vec(&Transaction {
                store_id,
                sequence: n,
                request_id: format!("placement/{n}"),
                events: [Version {
                    id: VersionId {
                        transaction: n,
                        ordinal: 0,
                    },
                    entity: entity(n),
                    event_time: Some(700 + n as i64),
                    predecessor: None,
                    prior_live: None,
                    operation: Operation::Put {
                        payload: payload(n),
                    },
                }],
            })?;
            ensure(body.len() < 1024, "fixture may trigger compression")?;
            let mut bytes = b"QTF1\0".to_vec();
            bytes.extend((body.len() as u32).to_be_bytes());
            bytes.extend(body);
            bytes.extend(Sha256::digest(&bytes));
            let frame = bytes.len();
            cumulative += frame as u64;
            bytes.extend((frame as u32).to_be_bytes());
            bytes.extend(b"QPR1");
            bytes.extend(store_id);
            for word in [n, n, cumulative] {
                bytes.extend(word.to_be_bytes());
            }
            bytes.extend(1u32.to_be_bytes());
            bytes.extend(Sha256::digest(&bytes[frame..]));
            Ok(Object {
                length: bytes.len() as u64,
                digest: Sha256::digest(&bytes).into(),
            })
        })
        .collect()
}
