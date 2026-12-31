use qoredb::{Mutation, Operation, TransactionRequest};

pub(super) fn put(entity: &str, value: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(-3),
        operation: Operation::Put {
            payload: value.into(),
        },
    }
}

pub(super) fn input(base: &Pin, i: u64) -> Submission {
    let mut mutations = vec![put(&format!("inventory/{i:04}"), &format!("item {i}"))];
    if i.is_multiple_of(3) {
        mutations.push(put(&format!("ledger/{i:04}"), "posted"));
    }
    Submission {
        base: base.clone(),
        request: TransactionRequest {
            request_id: format!("request/{:04}", (i * 503) % 1009),
            conditions: vec![],
            mutations,
        },
    }
}
