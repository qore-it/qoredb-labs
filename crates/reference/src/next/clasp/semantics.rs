mod branches;
mod packs;
mod phantom;
mod predicates;

use super::Mode;
use crate::next::{Decision, Engine, IndexLayout, Layout};
use qoredb::{Mutation, Operation, StoreId, TransactionRequest};
use serde_json::Value;
use std::path::Path;

fn put(entity: &str, payload: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(7),
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}

fn delete(entity: &str, reason: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(7),
        operation: Operation::Delete {
            reason: reason.into(),
        },
    }
}

fn restore(entity: &str, payload: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(7),
        operation: Operation::Restore {
            payload: payload.into(),
        },
    }
}

fn request(
    request_id: &str,
    conditions: Vec<qoredb::Condition>,
    mutations: Vec<Mutation>,
) -> TransactionRequest {
    TransactionRequest {
        request_id: request_id.into(),
        conditions,
        mutations,
    }
}

fn create(path: &Path, mode: Mode) -> Engine {
    let mut db = Engine::create_with_index(Layout::local(path), IndexLayout::Paired).unwrap();
    db.disk.clasp = mode;
    db
}

fn reopen(path: &Path, mode: Mode) -> Engine {
    let mut db = Engine::open_at(Layout::local(path)).unwrap();
    db.disk.clasp = mode;
    db
}

fn normal(decision: &Decision) -> Value {
    let mut row = decision.clone();
    row.outcome.store_id = StoreId([0; 16]);
    row.intent.clear();
    serde_json::to_value(row).unwrap()
}

fn normal_all(decisions: &[Decision]) -> Vec<Value> {
    decisions.iter().map(normal).collect()
}

fn compare_modes(label: &str, case: fn(&Path, Mode) -> Value) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let expected = case(
        &dir.path().join(format!("{label}-original")),
        Mode::Original,
    );
    for (suffix, mode) in [("wide", Mode::Wide), ("covered", Mode::Covered)] {
        let got = case(&dir.path().join(format!("{label}-{suffix}")), mode);
        assert_eq!(got, expected, "{label} diverged under {mode:?}");
    }
    expected
}

#[test]
fn predicates_conflict_order_and_stale_base_match_across_modes() {
    compare_modes("predicates", predicates::case_predicates);
}

#[test]
fn batch_phantom_and_missing_dependency_match_across_modes() {
    compare_modes("phantom", phantom::case_phantom_dependency);
}

#[test]
fn branch_isolation_delete_restore_and_retry_match_across_modes() {
    compare_modes("branches", branches::case_branches_history);
}

#[test]
fn delivery_relocation_reopen_and_pack_verify_match_across_modes() {
    compare_modes("packs", packs::case_delivery_packs_reopen);
}
