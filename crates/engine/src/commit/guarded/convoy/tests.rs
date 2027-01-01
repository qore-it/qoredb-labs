use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::{
    Conflict, Cut, PageLimits, Selector, Store, StoreOptions, TransactionRequest, TransactionStatus,
};

use super::{Resolvers, set_crash};
mod conflicts;
mod errors;
mod groups;
mod reopen;
mod rollback;
mod semantics;
mod support;

const CHILD_ENV: &str = "QOREDB_CONVOY_CRASH_CHILD";
const ROOT_ENV: &str = "QOREDB_CONVOY_CRASH_ROOT";
const AFTER_ENV: &str = "QOREDB_CONVOY_CRASH_AFTER";
const PARALLEL_ENV: &str = "QOREDB_CONVOY_CRASH_PARALLEL";
const TEST_NAME: &str = "commit::guarded::convoy::tests::recover_around_group_source_commit";

fn group_inputs(base: Cut) -> Vec<(Cut, TransactionRequest)> {
    let write_a = support::request(
        "convoy/write-a",
        vec![support::range("site/0000", "site/1024")],
        vec![support::put("site/0001/x", "a")],
    );
    vec![
        (base, write_a.clone()),
        (
            base,
            support::request(
                "convoy/read",
                vec![support::absent("site/9999/missing")],
                vec![],
            ),
        ),
        (
            base,
            support::request(
                "convoy/write-b",
                vec![support::range("site/2048", "site/3072")],
                vec![support::put("site/2049/x", "b")],
            ),
        ),
        (
            base,
            support::request(
                "convoy/conflict-parent",
                vec![support::absent("seed")],
                vec![support::put("convoy/never", "x")],
            ),
        ),
        (
            base,
            support::request(
                "convoy/conflict-phantom",
                vec![support::range("site/0000", "site/1024")],
                vec![],
            ),
        ),
        (base, write_a),
    ]
}

fn run_child(root: PathBuf, after: bool, parallel: bool) -> ! {
    let mut db = support::open(&root);
    let base = db.pin(None).unwrap();
    let inputs = group_inputs(base);
    let pool = Resolvers::new(parallel).unwrap();
    set_crash(after);
    match pool.transact(&mut db, inputs) {
        Ok(done) => panic!(
            "convoy crash point ({after}) did not exit; accepted={}",
            done.accepted
        ),
        Err(error) => panic!("convoy failed before crash point ({after}): {error}"),
    }
}

fn spawn(root: &Path, after: bool, parallel: bool) -> (Option<i32>, String) {
    let output = Command::new(std::env::current_exe().expect("test executable"))
        .arg("--exact")
        .arg(TEST_NAME)
        .arg("--nocapture")
        .env(CHILD_ENV, "1")
        .env(ROOT_ENV, root)
        .env(AFTER_ENV, if after { "1" } else { "0" })
        .env(PARALLEL_ENV, if parallel { "1" } else { "0" })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn convoy crash child");
    let mut log = String::from_utf8_lossy(&output.stdout).into_owned();
    log.push_str(&String::from_utf8_lossy(&output.stderr));
    (output.status.code(), log)
}

#[test]
fn recover_around_group_source_commit() {
    if std::env::var_os(CHILD_ENV).is_some() {
        let root = PathBuf::from(std::env::var_os(ROOT_ENV).expect("child root env"));
        let after = std::env::var(AFTER_ENV).expect("child after env") == "1";
        let parallel = std::env::var(PARALLEL_ENV).expect("child parallel env") == "1";
        run_child(root, after, parallel);
    }
    for parallel in [false, true] {
        for after in [false, true] {
            let tmp = tempfile::tempdir().unwrap();
            let seed_root = tmp.path().join("seed");
            let mut seed_db = Store::create(&seed_root, StoreOptions::default()).unwrap();
            seed_db
                .commit(&support::commit_request(
                    "seed",
                    vec![
                        support::put("site/0001/h", "history"),
                        support::put("seed", "s"),
                    ],
                ))
                .unwrap();
            let seed_info = seed_db.info().unwrap();
            drop(seed_db);
            let crash_root = tmp.path().join("crash");
            support::copy_root(&seed_root, &crash_root);
            let control_root = tmp.path().join("control");
            support::copy_root(&seed_root, &control_root);

            let mut control = support::open(&control_root);
            let base = control.pin(None).unwrap();
            let inputs = group_inputs(base);
            let control_pool = Resolvers::new(parallel).unwrap();
            let expected = control_pool.transact(&mut control, inputs.clone()).unwrap();
            assert_eq!(expected.accepted, 5);
            assert_eq!(expected.outcomes.len(), 6);
            assert_eq!(expected.outcomes[0].status, TransactionStatus::Committed);
            assert_eq!(expected.outcomes[1].status, TransactionStatus::ReadOnly);
            assert_eq!(expected.outcomes[2].status, TransactionStatus::Committed);
            assert_eq!(expected.outcomes[3].status, TransactionStatus::Conflict);
            assert_eq!(expected.outcomes[4].status, TransactionStatus::Conflict);
            assert_eq!(expected.outcomes[5], expected.outcomes[0]);
            assert_eq!(
                expected.outcomes[4].conflict,
                Some(Conflict::Condition { index: 0 })
            );
            let expected_info = control.info().unwrap();
            drop(control);

            let (code, log) = spawn(&crash_root, after, parallel);
            let want = if after { 90 } else { 89 };
            assert_eq!(code, Some(want), "parallel={parallel} after={after}: {log}");

            let mut db = support::open(&crash_root);
            let entries = [
                "convoy/write-a",
                "convoy/read",
                "convoy/write-b",
                "convoy/conflict-parent",
                "convoy/conflict-phantom",
            ];
            if after {
                assert_eq!(db.info().unwrap(), expected_info);
                for (index, id) in entries.iter().enumerate() {
                    assert_eq!(
                        db.outcome(id).unwrap().as_ref(),
                        Some(&expected.outcomes[index]),
                        "{id}"
                    );
                }
                let old = db.pin(Some(base.sequence)).unwrap();
                let current = db.pin(None).unwrap();
                assert!(
                    db.point(old, "site/0001/x", Selector::Latest)
                        .unwrap()
                        .is_none()
                );
                assert!(
                    db.point(old, "site/2049/x", Selector::Latest)
                        .unwrap()
                        .is_none()
                );
                assert_eq!(
                    db.point(old, "seed", Selector::Latest)
                        .unwrap()
                        .unwrap()
                        .operation
                        .payload(),
                    Some("s")
                );
                let at_one = db.pin(Some(base.sequence + 1)).unwrap();
                assert_eq!(
                    db.point(at_one, "site/0001/x", Selector::Latest)
                        .unwrap()
                        .unwrap()
                        .operation
                        .payload(),
                    Some("a")
                );
                assert!(
                    db.point(at_one, "site/2049/x", Selector::Latest)
                        .unwrap()
                        .is_none()
                );
                assert_eq!(
                    db.point(current, "site/2049/x", Selector::Latest)
                        .unwrap()
                        .unwrap()
                        .operation
                        .payload(),
                    Some("b")
                );
                let feed = db
                    .feed(current, base.sequence, PageLimits::default())
                    .unwrap();
                assert_eq!(
                    feed.items
                        .iter()
                        .map(|tx| tx.request_id.as_str())
                        .collect::<Vec<_>>(),
                    ["convoy/write-a", "convoy/write-b"]
                );
                let retried = control_pool.transact(&mut db, inputs.clone()).unwrap();
                assert_eq!(retried.outcomes, expected.outcomes);
                assert_eq!(retried.accepted, 0);
                assert_eq!(db.info().unwrap(), expected_info);
            } else {
                assert_eq!(db.info().unwrap(), seed_info);
                for id in entries {
                    assert_eq!(db.outcome(id).unwrap(), None, "{id}");
                }
                let old = db.pin(None).unwrap();
                assert!(
                    db.point(old, "site/0001/x", Selector::Latest)
                        .unwrap()
                        .is_none()
                );
                assert!(
                    db.point(old, "site/2049/x", Selector::Latest)
                        .unwrap()
                        .is_none()
                );
                assert!(
                    db.feed(old, base.sequence, PageLimits::default())
                        .unwrap()
                        .items
                        .is_empty()
                );
                let retried = control_pool.transact(&mut db, inputs.clone()).unwrap();
                assert_eq!(retried.outcomes, expected.outcomes);
                assert_eq!(retried.accepted, expected.accepted);
                assert_eq!(db.info().unwrap(), expected_info);
                let again = control_pool.transact(&mut db, inputs).unwrap();
                assert_eq!(again.outcomes, expected.outcomes);
                assert_eq!(again.accepted, 0);
                assert_eq!(db.info().unwrap(), expected_info);
            }
        }
    }
}
