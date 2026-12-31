use super::super::validate;
use super::*;

#[test]
fn validation_matches_ordinary_shape_and_limit_rules() {
    let mut req = request(vec![Condition::Head {}], vec![]);
    assert!(validate(&req).is_ok());

    req.request_id.clear();
    expect_invalid(validate(&req), "IDs must have 1..=256 UTF-8 bytes");
    req.request_id = "x".repeat(qoredb::MAX_ID_BYTES + 1);
    expect_invalid(validate(&req), "IDs must have 1..=256 UTF-8 bytes");
    req.request_id = "id".into();

    req.conditions.clear();
    expect_invalid(validate(&req), "transaction has no conditions or writes");

    req.conditions = vec![Condition::Head {}; qoredb::MAX_MUTATIONS + 1];
    expect_limit(validate(&req), "transaction exceeds 256 conditions");

    req.conditions = vec![Condition::Unchanged {
        entity: String::new(),
    }];
    expect_invalid(validate(&req), "IDs must have 1..=256 UTF-8 bytes");

    req.conditions = vec![Condition::Version {
        entity: "a".into(),
        version: VersionId {
            transaction: 0,
            ordinal: 0,
        },
    }];
    expect_invalid(validate(&req), "invalid expected version");
    req.conditions = vec![Condition::Version {
        entity: "a".into(),
        version: VersionId {
            transaction: 1,
            ordinal: qoredb::MAX_MUTATIONS as u16,
        },
    }];
    expect_invalid(validate(&req), "invalid expected version");

    req.conditions = vec![Condition::Range {
        start: "z".into(),
        end: "a".into(),
    }];
    expect_invalid(validate(&req), "transaction range must have start < end");
    req.conditions = vec![Condition::Empty {
        start: "a".into(),
        end: "a".into(),
    }];
    expect_invalid(validate(&req), "transaction range must have start < end");
    req.conditions = vec![Condition::Range {
        start: String::new(),
        end: "a".into(),
    }];
    expect_invalid(validate(&req), "IDs must have 1..=256 UTF-8 bytes");

    req.conditions = vec![Condition::Head {}];
    req.mutations = (0..=qoredb::MAX_MUTATIONS)
        .map(|n| put(&format!("m{n}"), ""))
        .collect();
    expect_limit(validate(&req), "transaction exceeds 256 mutations");

    req.mutations = vec![put("dup", "one"), put("dup", "two")];
    expect_invalid(validate(&req), "an entity occurs twice in a transaction");

    req.mutations = vec![put("", "one")];
    expect_invalid(validate(&req), "IDs must have 1..=256 UTF-8 bytes");

    let oversized = "x".repeat(qoredb::MAX_VALUE_BYTES + 1);
    req.mutations = vec![put("a", &oversized)];
    expect_limit(validate(&req), "mutation body exceeds 1 MiB");
    req.mutations = vec![mutation("a", Operation::Delete { reason: oversized })];
    expect_limit(validate(&req), "mutation body exceeds 1 MiB");

    let chunk = "x".repeat(900_000);
    req.mutations = (0..5).map(|n| put(&format!("k{n}"), &chunk)).collect();
    expect_limit(validate(&req), "batch body exceeds 4 MiB");
}

#[test]
fn canonical_frame_limit_precedes_mutation_shape_checks() {
    let escaped = "\u{1}".repeat(qoredb::MAX_VALUE_BYTES);
    let req = request(
        vec![Condition::Head {}],
        vec![put("dup", &escaped), put("dup", &escaped)],
    );
    expect_limit(validate(&req), "canonical JSON exceeds frame limit");
}

#[test]
fn validation_accepts_bounded_boundaries() {
    let req = TransactionRequest {
        request_id: "r".repeat(qoredb::MAX_ID_BYTES),
        conditions: vec![
            Condition::Head {},
            Condition::Version {
                entity: "k".into(),
                version: VersionId {
                    transaction: 1,
                    ordinal: (qoredb::MAX_MUTATIONS - 1) as u16,
                },
            },
            Condition::Range {
                start: "a".into(),
                end: "b".into(),
            },
        ],
        mutations: vec![],
    };
    assert!(validate(&req).is_ok());

    let req = TransactionRequest {
        request_id: "many".into(),
        conditions: vec![Condition::Head {}; qoredb::MAX_MUTATIONS],
        mutations: (0..qoredb::MAX_MUTATIONS)
            .map(|n| put(&format!("m{n}"), ""))
            .collect(),
    };
    assert!(validate(&req).is_ok());

    let req = TransactionRequest {
        request_id: "body".into(),
        conditions: vec![],
        mutations: vec![put(
            &"e".repeat(qoredb::MAX_ID_BYTES),
            &"p".repeat(qoredb::MAX_VALUE_BYTES),
        )],
    };
    assert!(validate(&req).is_ok());
}
