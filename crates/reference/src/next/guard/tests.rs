use std::collections::BTreeMap;

use qoredb::{
    Condition, Conflict, Cut, Mutation, Operation, StoreId, TransactionOutcome, TransactionRequest,
    TransactionStatus, Version, VersionId,
};

use super::super::{Error, Result};
use super::{Predecessor, View};

struct Fake {
    latest: BTreeMap<String, Version>,
    calls: Vec<String>,
}

impl Fake {
    fn new(versions: impl IntoIterator<Item = Version>) -> Self {
        Self {
            latest: versions
                .into_iter()
                .map(|version| (version.entity.clone(), version))
                .collect(),
            calls: Vec::new(),
        }
    }
}

impl View for Fake {
    fn latest(&mut self, entity: &str) -> Result<Option<Predecessor>> {
        self.calls.push(format!("latest:{entity}"));
        Ok(self.latest.get(entity).map(Predecessor::from))
    }

    fn range(&mut self, start: &str, end: &str, remaining: &mut usize) -> Result<Vec<Predecessor>> {
        self.calls.push(format!("range:{start}:{end}"));
        let mut rows = Vec::new();
        for (key, version) in &self.latest {
            if key.as_str() < start || key.as_str() >= end {
                continue;
            }
            if *remaining == 0 {
                return Err(Error::Limit("transaction exceeds range validation budget"));
            }
            *remaining -= 1;
            rows.push(Predecessor::from(version));
        }
        Ok(rows)
    }
}

fn cut(sequence: u64) -> Cut {
    Cut {
        store_id: StoreId([9; 16]),
        sequence,
    }
}

fn store() -> StoreId {
    StoreId([9; 16])
}

fn version(tx: u64, ordinal: u16, entity: &str) -> Version {
    Version {
        id: VersionId {
            transaction: tx,
            ordinal,
        },
        entity: entity.into(),
        event_time: Some(tx as i64),
        predecessor: None,
        prior_live: None,
        operation: Operation::Put {
            payload: "value".into(),
        },
    }
}

fn tombstone(tx: u64, ordinal: u16, entity: &str, prior_live: Option<VersionId>) -> Version {
    Version {
        operation: Operation::Delete {
            reason: "gone".into(),
        },
        prior_live,
        ..version(tx, ordinal, entity)
    }
}

fn mutation(entity: &str, operation: Operation) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(11),
        operation,
    }
}

fn put(entity: &str, payload: &str) -> Mutation {
    mutation(
        entity,
        Operation::Put {
            payload: payload.into(),
        },
    )
}

fn request(conditions: Vec<Condition>, mutations: Vec<Mutation>) -> TransactionRequest {
    TransactionRequest {
        request_id: "tx".into(),
        conditions,
        mutations,
    }
}

fn expect_invalid(result: Result<()>, expected: &str) {
    match result {
        Err(Error::Invalid(message)) => assert_eq!(message, expected),
        _ => panic!("expected invalid error"),
    }
}

fn expect_limit(result: Result<()>, expected: &str) {
    match result {
        Err(Error::Limit(message)) => assert_eq!(message, expected),
        _ => panic!("expected limit error"),
    }
}

fn outcome(
    base: u64,
    head: u64,
    status: TransactionStatus,
    conflict: Option<Conflict>,
) -> TransactionOutcome {
    TransactionOutcome {
        store_id: store(),
        request_id: "tx".into(),
        base: Some(base),
        checked_through: head,
        status,
        sequence: None,
        events: 0,
        conflict,
    }
}

mod planning;
mod validation;
