use qoredb::{CommitRequest, Error, Mutation, Operation};

fn mutation(entity: &str, operation: Operation) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: None,
        operation,
    }
}

#[test]
fn preflight_counts_payload_and_does_not_require_history() {
    let mut request = CommitRequest {
        request_id: "inventory/1".into(),
        mutations: vec![
            mutation(
                "a",
                Operation::Restore {
                    payload: "é".into(),
                },
            ),
            mutation(
                "b",
                Operation::Delete {
                    reason: "unrelated bytes".into(),
                },
            ),
        ],
    };
    assert_eq!(request.validate_shape().unwrap(), 2);
    request.mutations.push(request.mutations[0].clone());
    assert!(matches!(request.validate_shape(), Err(Error::Invalid(_))));
}

#[test]
fn preflight_enforces_canonical_byte_expansion_not_just_payload_length() {
    let escaped = "\0".repeat(768 * 1024);
    let request = CommitRequest {
        request_id: "inventory/2".into(),
        mutations: vec![
            mutation(
                "a",
                Operation::Put {
                    payload: escaped.clone(),
                },
            ),
            mutation("b", Operation::Put { payload: escaped }),
        ],
    };
    assert!(matches!(
        request.validate_shape(),
        Err(Error::Limit("canonical JSON exceeds frame limit"))
    ));
}
