use std::path::{Path, PathBuf};

use crate::schema::{ENTITIES, HISTORY};
use crate::{
    CommitRequest, Condition, Cut, Mutation, Operation, Page, PageLimits, Selector, Store,
    StoreOptions, TransactionOutcome, TransactionRequest, VersionId,
};

use super::super::Resolvers;

pub(super) fn put(entity: &str, payload: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(11),
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}

pub(super) fn delete(entity: &str, reason: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(11),
        operation: Operation::Delete {
            reason: reason.into(),
        },
    }
}

pub(super) fn restore(entity: &str, payload: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(11),
        operation: Operation::Restore {
            payload: payload.into(),
        },
    }
}

pub(super) fn request(
    id: &str,
    conditions: Vec<Condition>,
    mutations: Vec<Mutation>,
) -> TransactionRequest {
    TransactionRequest {
        request_id: id.into(),
        conditions,
        mutations,
    }
}

pub(super) fn unchanged(entity: &str) -> Condition {
    Condition::Unchanged {
        entity: entity.into(),
    }
}

pub(super) fn version(entity: &str, transaction: u64, ordinal: u16) -> Condition {
    Condition::Version {
        entity: entity.into(),
        version: VersionId {
            transaction,
            ordinal,
        },
    }
}

pub(super) fn absent(entity: &str) -> Condition {
    Condition::Absent {
        entity: entity.into(),
    }
}

pub(super) fn range(start: &str, end: &str) -> Condition {
    Condition::Range {
        start: start.into(),
        end: end.into(),
    }
}

pub(super) fn empty(start: &str, end: &str) -> Condition {
    Condition::Empty {
        start: start.into(),
        end: end.into(),
    }
}

pub(super) fn head() -> Condition {
    Condition::Head {}
}

pub(super) fn commit_request(id: &str, mutations: Vec<Mutation>) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations,
    }
}

pub(super) fn create(root: &Path) -> Store {
    Store::create(root, StoreOptions::default()).expect("create store")
}

pub(super) fn open(root: &Path) -> Store {
    Store::open(root, StoreOptions::default()).expect("open store")
}

pub(super) fn copy_root(source: &Path, dest: &Path) {
    std::fs::create_dir(dest).expect("create copy directory");
    std::fs::copy(source.join(crate::STORE_FILE), dest.join(crate::STORE_FILE))
        .expect("copy authority");
}

pub(super) fn copy_roots(tmp: &tempfile::TempDir, base: &Path) -> [PathBuf; 3] {
    let roots = [
        tmp.path().join("one"),
        tmp.path().join("four"),
        tmp.path().join("scalar"),
    ];
    for root in &roots {
        copy_root(base, root);
    }
    roots
}

pub(super) fn seeded_copies(tmp: &tempfile::TempDir, requests: &[CommitRequest]) -> [PathBuf; 3] {
    let base = tmp.path().join("seed-base");
    {
        let mut db = create(&base);
        for request in requests {
            db.commit(request).expect("seed commit");
        }
    }
    copy_roots(tmp, &base)
}

pub(super) fn scalar_group(
    store: &mut Store,
    inputs: &[(Cut, TransactionRequest)],
) -> (Vec<TransactionOutcome>, u8) {
    let mut outcomes = Vec::with_capacity(inputs.len());
    let mut accepted = 0u8;
    for (index, (base, request)) in inputs.iter().enumerate() {
        let before = store.info().expect("head before scalar").head;
        let outcome = store.transact(*base, request).expect("scalar transact");
        let after = store.info().expect("head after scalar").head;
        if after > before {
            accepted |= 1 << index;
        }
        outcomes.push(outcome);
    }
    (outcomes, accepted)
}

pub(super) fn compare_pools(
    one: &Resolvers,
    four: &Resolvers,
    one_db: &mut Store,
    four_db: &mut Store,
    scalar_db: &mut Store,
    inputs: &[(Cut, TransactionRequest)],
) -> (Vec<TransactionOutcome>, u8) {
    let one_done = one
        .transact(one_db, inputs.to_vec())
        .expect("one-resolver transaction");
    let four_done = four
        .transact(four_db, inputs.to_vec())
        .expect("four-resolver transaction");
    let (scalar_outcomes, scalar_accepted) = scalar_group(scalar_db, inputs);
    assert_eq!(one_done.outcomes, scalar_outcomes);
    assert_eq!(four_done.outcomes, scalar_outcomes);
    assert_eq!(one_done.accepted, scalar_accepted);
    assert_eq!(four_done.accepted, scalar_accepted);
    (scalar_outcomes, scalar_accepted)
}

pub(super) fn assert_page_eq<T: PartialEq + std::fmt::Debug, C: PartialEq + std::fmt::Debug>(
    left: Page<T, C>,
    right: Page<T, C>,
) {
    assert_eq!(left.cut, right.cut);
    assert_eq!(left.items, right.items);
    assert_eq!(left.next, right.next);
    assert_eq!(left.examined, right.examined);
    assert_eq!(left.decoded_bytes, right.decoded_bytes);
}

pub(super) fn assert_same_state(left: &Store, right: &Store, cut: Cut, entities: &[&str]) {
    assert_eq!(left.info().unwrap(), right.info().unwrap());
    for entity in entities {
        for selector in [Selector::Latest, Selector::Oldest] {
            assert_eq!(
                left.point(cut, entity, selector).unwrap(),
                right.point(cut, entity, selector).unwrap(),
                "{entity} / {selector:?}"
            );
        }
        assert_page_eq(
            left.history(cut, entity, 0, PageLimits::default()).unwrap(),
            right
                .history(cut, entity, 0, PageLimits::default())
                .unwrap(),
        );
    }
    let limits = PageLimits {
        rows: 256,
        ..PageLimits::default()
    };
    assert_page_eq(
        left.range(cut, None, limits).unwrap(),
        right.range(cut, None, limits).unwrap(),
    );
    assert_page_eq(
        left.feed(cut, 0, limits).unwrap(),
        right.feed(cut, 0, limits).unwrap(),
    );
    assert_page_eq(
        left.feed(cut, cut.sequence, limits).unwrap(),
        right.feed(cut, cut.sequence, limits).unwrap(),
    );
}

pub(super) fn damage_index(store: &Store, lose_history: bool, entity: &str, sequence: u64) {
    let tx = store.begin_write().expect("begin damage");
    if lose_history {
        assert!(
            tx.open_table(HISTORY)
                .unwrap()
                .remove((entity, sequence))
                .unwrap()
                .is_some()
        );
    } else {
        assert!(
            tx.open_table(ENTITIES)
                .unwrap()
                .remove(entity)
                .unwrap()
                .is_some()
        );
    }
    tx.commit().unwrap();
}
