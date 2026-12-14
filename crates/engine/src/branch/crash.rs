use crate::{
    CommitRequest, Condition, Mutation, Operation, PageLimits, RecoveryMode, Store, StoreOptions,
    TransactionRequest, TransactionStatus,
};
use std::{cell::Cell, os::unix::process::ExitStatusExt, process::Command};

thread_local! {
    static ABORT:Cell<Option<bool>>=const{Cell::new(None)};
}

pub(super) fn reach(committed: bool) {
    if ABORT.get() == Some(committed) {
        std::process::abort();
    }
}

fn put(entity: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(-10),
        operation: Operation::Put {
            payload: "value".into(),
        },
    }
}

fn request(phase: &str) -> TransactionRequest {
    TransactionRequest {
        request_id: "approved".into(),
        conditions: vec![Condition::Absent {
            entity: if phase == "conflict" { "old" } else { "new" }.into(),
        }],
        mutations: vec![put("new"), put("old")],
    }
}

#[test]
fn branch_publication() {
    if let Some(path) = std::env::var_os("QOREDB_TEST_BRANCH_DIR") {
        let mut db = Store::open(path, StoreOptions::default()).unwrap();
        let phase = std::env::var("QOREDB_TEST_BRANCH_PHASE").unwrap();
        ABORT.set(Some(
            std::env::var("QOREDB_TEST_BRANCH_AFTER").unwrap() == "yes",
        ));
        if phase == "fork" {
            db.fork("trial", &db.branch_pin("main", None).unwrap())
                .unwrap();
        } else {
            db.branch_transact(&db.branch_pin("trial", None).unwrap(), &request(&phase))
                .unwrap();
        }
        panic!("did not reach publication boundary");
    }
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for phase in ["fork", "write", "conflict"] {
            for after in [true, false] {
                recover(mode, phase, after);
            }
        }
    }
}

fn recover(mode: RecoveryMode, phase: &str, after: bool) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("db");
    let opts = StoreOptions::default();
    let mut db = Store::create_with_recovery(&root, opts, mode).unwrap();
    db.commit(&CommitRequest {
        request_id: "approved".into(),
        mutations: vec![put("old")],
    })
    .unwrap();
    let main = db.info().unwrap();
    let base = db.branch_pin("main", None).unwrap();
    if phase != "fork" {
        db.fork("trial", &base).unwrap();
    }
    drop(db);
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "branch::crash::branch_publication"])
        .env("QOREDB_TEST_BRANCH_DIR", &root)
        .env("QOREDB_TEST_BRANCH_PHASE", phase)
        .env("QOREDB_TEST_BRANCH_AFTER", if after { "yes" } else { "no" })
        .output()
        .unwrap();
    assert_eq!(
        result.status.signal(),
        Some(6),
        "{mode:?}/{phase}/{after}: {result:?}"
    );
    let mut db = Store::open(&root, opts).unwrap();
    assert_eq!(db.info().unwrap(), main);
    assert_eq!(
        db.branches(None, 1).unwrap().items.len(),
        usize::from(phase != "fork" || after)
    );
    let registered = db.fork("trial", &base).unwrap();
    let prev = db.branch_outcome("trial", "approved").unwrap();
    assert_eq!(prev.is_some(), phase != "fork" && after);
    assert_eq!(
        registered.own_events,
        if phase == "write" && after { 2 } else { 0 }
    );
    let inherited = db.branch_pin("trial", Some(1)).unwrap();
    let tx = request(phase);
    let receipt = db.branch_transact(&inherited, &tx).unwrap();
    assert_eq!(db.branch_transact(&inherited, &tx).unwrap(), receipt);
    if let Some(saved) = prev {
        assert_eq!(saved, receipt);
    }
    assert_eq!(
        receipt.outcome.status,
        if phase == "conflict" {
            TransactionStatus::Conflict
        } else {
            TransactionStatus::Committed
        }
    );
    let end = db.branch_pin("trial", None).unwrap();
    let audit = db.branch_audit(&end, 0, PageLimits::default()).unwrap();
    assert_eq!(audit.events, if phase == "conflict" { 1 } else { 3 });
    assert_eq!(db.info().unwrap(), main);
}
