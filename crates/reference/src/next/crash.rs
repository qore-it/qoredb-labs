//! Only the unit-test binary has process interruption points.
use super::*;
use qoredb::{Condition, Mutation, Operation, TransactionStatus};
use std::{fs, process::Command};

pub(super) fn stop(stage: &str) {
    if std::env::var("QOREDB_KEEL_CHILD_STOP").as_deref() == Ok(stage) {
        std::process::exit(91);
    }
}

fn row(name: &str, key: &str) -> TransactionRequest {
    TransactionRequest {
        request_id: name.into(),
        conditions: vec![Condition::Absent { entity: key.into() }],
        mutations: [key, &format!("{key}/event")]
            .map(|k| Mutation {
                entity: k.into(),
                event_time: Some(-7),
                operation: Operation::Put {
                    payload: name.into(),
                },
            })
            .to_vec(),
    }
}

fn inputs(engine: &mut Engine) -> Vec<Submission> {
    let base = engine.pin("main", Some(1)).unwrap();
    (0..8)
        .map(|i| Submission {
            base: base.clone(),
            request: if i == 7 {
                row("denied", "initial")
            } else {
                row(&format!("req/{i}"), &format!("k{i}"))
            },
        })
        .collect()
}

fn interrupted_writer(path: PathBuf) -> ! {
    let mut engine = Engine::open(path).unwrap();
    if std::env::var_os("QOREDB_KEEL_CHILD_MOVE").is_some() {
        engine
            .relocate(1, Placement::Online, Encoding::Framed)
            .unwrap();
    } else {
        let group = inputs(&mut engine);
        engine.transact_batch(&group).unwrap();
    }
    panic!("did not reach requested interruption point");
}

fn interrupt(path: &Path, stage: &str, replacing: bool) {
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .args([
            "--exact",
            "next::crash::process_loss_keeps_whole_publication_and_reclaims_only_inactive_paths",
            "--nocapture",
        ])
        .env("QOREDB_KEEL_CHILD_ROOT", path)
        .env("QOREDB_KEEL_CHILD_STOP", stage)
        .env_remove("QOREDB_KEEL_CHILD_MOVE");
    if replacing {
        child.env("QOREDB_KEEL_CHILD_MOVE", "1");
    }
    let result = child.output().unwrap();
    assert_eq!(result.status.code(), Some(91), "{stage}: {result:?}");
}

fn seed(path: &Path) -> (Pin, Decision) {
    let mut engine = Engine::create(path).unwrap();
    let base = engine.pin("main", None).unwrap();
    let committed = engine.transact(&base, &row("initial", "initial")).unwrap();
    (engine.pin("main", None).unwrap(), committed)
}

fn inventory(path: &Path) -> Vec<PathBuf> {
    let mut all = vec![];
    for item in fs::read_dir(path).unwrap() {
        let p = item.unwrap().path();
        if p.is_dir() {
            all.extend(inventory(&p));
        } else {
            all.push(p);
        }
    }
    all.sort();
    all
}

#[test]
fn process_loss_keeps_whole_publication_and_reclaims_only_inactive_paths() {
    if let Some(path) = std::env::var_os("QOREDB_KEEL_CHILD_ROOT") {
        interrupted_writer(path.into());
    }
    for replacing in [false, true] {
        for stage in [
            "planned",
            "partial",
            "staged",
            "renamed",
            "selected",
            "retiring",
            "before-ack",
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let path = tmp.path().join("db");
            let (pin, initial) = seed(&path);
            let old = inventory(&path);
            interrupt(&path, stage, replacing);
            let committed = matches!(stage, "renamed" | "selected" | "retiring" | "before-ack");
            let mut engine = Engine::open(&path).unwrap();
            assert_eq!(engine.work().rolled_back_switches, u64::from(!committed));
            assert_eq!(
                engine.work().recovered_switches,
                u64::from(committed && stage != "before-ack")
            );
            assert!(!path.join("PENDING").exists() && !path.join("NEW").exists());
            if !committed {
                assert_eq!(inventory(&path), old);
            }
            assert_eq!(
                engine.get(&pin, "initial").unwrap().as_ref(),
                Some(&initial.events[0])
            );
            assert_eq!(engine.decision(1).unwrap(), initial);
            if replacing {
                let current = engine.verify_pack(1).unwrap();
                assert_eq!(
                    current.placement,
                    if committed {
                        Placement::Online
                    } else {
                        Placement::Hot
                    }
                );
                assert_eq!(
                    current.encoding,
                    if committed {
                        Encoding::Framed
                    } else {
                        Encoding::Json
                    }
                );
                assert_eq!(inventory(&path).len(), old.len());
            } else {
                let info = engine.info().unwrap();
                assert_eq!(info.decisions, if committed { 9 } else { 1 });
                assert_eq!(info.events, if committed { 16 } else { 2 });
                let group = inputs(&mut engine);
                for row in &group {
                    assert_eq!(
                        engine
                            .outcome("main", &row.request.request_id)
                            .unwrap()
                            .is_some(),
                        committed
                    );
                }
                let outcomes = engine.transact_batch(&group).unwrap();
                assert_eq!(outcomes[7].outcome.status, TransactionStatus::Conflict);
                assert_eq!(engine.info().unwrap().decisions, 9);
                assert_eq!(engine.info().unwrap().revision, 2);
                assert_eq!(engine.work().switches, u64::from(!committed));
                assert_eq!(
                    engine
                        .replay(
                            Cursor {
                                store_id: pin.store_id,
                                after: 1
                            },
                            8
                        )
                        .unwrap(),
                    outcomes
                );
                assert_eq!(engine.verify_pack(9).unwrap().decisions, 8);
            }
            drop(engine);
            assert!(Engine::open(&path).is_ok());
        }
    }
}

#[test]
fn ambiguous_or_damaged_switch_is_never_shortened() {
    for damage in ["CURRENT", "PENDING", "hot", "index"] {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("db");
        seed(&home);
        let before = inventory(&home);
        interrupt(&home, "selected", false);
        let mut path = home.join(damage);
        if path.is_dir() {
            path = inventory(&path)
                .into_iter()
                .find(|p| !before.contains(p))
                .unwrap();
        }
        let saved = fs::read(&path).unwrap();
        fs::write(&path, &saved[..saved.len() - 1]).unwrap();
        assert!(Engine::open(&home).is_err());
        assert!(home.join("PENDING").exists());
        assert!(before.iter().all(|p| p.exists()));
        fs::write(&path, saved).unwrap();
        let mut recovered = Engine::open(&home).unwrap();
        assert_eq!(recovered.verify_pack(9).unwrap().first, 2);
        assert_eq!(recovered.info().unwrap().decisions, 9);
    }
}
