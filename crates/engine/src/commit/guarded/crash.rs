use super::*;
use crate::{Operation, PageLimits, RecoveryMode, SearchOptions, StoreOptions};
use std::cell::Cell;
use std::os::unix::process::ExitStatusExt;
use std::process::Command;

thread_local! {
    static ABORT: Cell<Option<bool>> = const { Cell::new(None) };
}

pub(super) fn reach(committed: bool) {
    if ABORT.get() == Some(committed) {
        std::process::abort();
    }
}

fn put(key: &str) -> Mutation {
    Mutation {
        entity: key.into(),
        event_time: Some(11),
        operation: Operation::Put {
            payload: "receipt".into(),
        },
    }
}

fn request(kind: &str) -> TransactionRequest {
    TransactionRequest {
        request_id: "guarded".into(),
        conditions: vec![if kind == "conflict" {
            Condition::Absent {
                entity: "seed".into(),
            }
        } else {
            Condition::Unchanged {
                entity: "seed".into(),
            }
        }],
        mutations: if kind == "read" {
            vec![]
        } else {
            vec![put("left"), put("right")]
        },
    }
}

#[test]
fn recover_around_publication() {
    let options = StoreOptions::default();
    if let Some(path) = std::env::var_os("QOREDB_TEST_GUARDED_PATH") {
        let mut db = Store::open(path, options).unwrap();
        let base = db.pin(None).unwrap();
        let input = request(&std::env::var("QOREDB_TEST_GUARDED_KIND").unwrap());
        ABORT.set(Some(
            std::env::var("QOREDB_TEST_GUARDED_AFTER").unwrap() == "yes",
        ));
        db.transact(base, &input).unwrap();
        panic!("failed to reach crash boundary");
    }
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for (kind, status) in [
            ("write", TransactionStatus::Committed),
            ("read", TransactionStatus::ReadOnly),
            ("conflict", TransactionStatus::Conflict),
        ] {
            for after in [false, true] {
                let tmp = tempfile::tempdir().unwrap();
                let root = tmp.path().join("store");
                let mut db = Store::create_with_recovery(&root, options, mode).unwrap();
                db.index_text(None).unwrap();
                db.commit(&CommitRequest {
                    request_id: "start".into(),
                    mutations: vec![put("seed")],
                })
                .unwrap();
                let base = db.pin(None).unwrap();
                drop(db);
                let out = Command::new(std::env::current_exe().unwrap())
                    .args([
                        "--exact",
                        "commit::guarded::crash::recover_around_publication",
                    ])
                    .env("QOREDB_TEST_GUARDED_PATH", &root)
                    .env("QOREDB_TEST_GUARDED_KIND", kind)
                    .env(
                        "QOREDB_TEST_GUARDED_AFTER",
                        if after { "yes" } else { "no" },
                    )
                    .output()
                    .unwrap();
                assert_eq!(
                    out.status.signal(),
                    Some(6),
                    "{mode:?} {kind} {after}: {out:?}"
                );
                let mut db = Store::open(&root, options).unwrap();
                let found = db.outcome("guarded").unwrap();
                assert_eq!(found.is_some(), after);
                let before_retry = db.pin(None).unwrap();
                assert_eq!(
                    before_retry.sequence,
                    1 + u64::from(after && kind == "write")
                );
                assert_eq!(
                    db.text_progress().unwrap().unwrap().through,
                    before_retry.sequence
                );
                assert_eq!(
                    db.search(before_retry, "receipt", &SearchOptions::default())
                        .unwrap()
                        .total_hits,
                    if after && kind == "write" { 3 } else { 1 }
                );
                let result = db.transact(base, &request(kind)).unwrap();
                assert_eq!(result.status, status);
                if let Some(original) = found {
                    assert_eq!(original, result);
                }
                assert_eq!(db.transact(base, &request(kind)).unwrap(), result);
                let end = db.pin(None).unwrap();
                assert_eq!(end.sequence, 1 + u64::from(kind == "write"));
                let audit = db.audit_page(end, 0, PageLimits::default()).unwrap();
                assert_eq!(audit.events, if kind == "write" { 3 } else { 1 });
            }
        }
    }
}
