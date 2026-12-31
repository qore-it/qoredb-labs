//! Only the unit-test binary has process interruption points.
use super::*;
use qoredb::{Condition, Mutation, Operation, TransactionStatus};
use std::{fs, process::Command};

pub(super) fn stop(stage: &str) {
    if stopping(stage) {
        std::process::exit(91);
    }
}

pub(super) fn stopping(stage: &str) -> bool {
    std::env::var("QOREDB_KEEL_CHILD_STOP").as_deref() == Ok(stage)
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
    match std::env::var("QOREDB_KEEL_CHILD_ACTION").unwrap().as_str() {
        "move" => {
            engine
                .relocate(1, Placement::Online, Encoding::Framed)
                .unwrap();
        }
        "move-last" => {
            let last = engine.info().unwrap().decisions;
            let result = engine.relocate(last, Placement::Hot, Encoding::Json);
            for injection in ["failed-span", "failed-repair"] {
                if stopping(injection) {
                    assert!(matches!(result, Err(Error::OutcomeUnknown(_))));
                    assert!(matches!(engine.info(), Err(Error::NeedsRecovery)));
                    stop(injection);
                }
            }
            result.unwrap();
        }
        "consumer" => {
            engine.subscribe("recovered").unwrap();
        }
        "grow" => {
            engine.transact_batch(&growth(&engine)).unwrap();
        }
        "append" => {
            let group = inputs(&mut engine);
            engine.transact_batch(&group).unwrap();
        }
        "skein" => {
            engine.disk.skein = skein::Policy::Singles;
            let group = inputs(&mut engine);
            engine.transact_batch(&group[..3]).unwrap();
        }
        _ => panic!("unknown test action"),
    }
    panic!("did not reach requested interruption point");
}

fn interrupt(path: &Path, stage: &str, replacing: bool) {
    interrupt_as(path, stage, if replacing { "move" } else { "append" });
}

pub(super) fn growth(engine: &Engine) -> Vec<Submission> {
    let base = Pin {
        store_id: engine.info().unwrap().store_id,
        branch: "main".into(),
        sequence: 1,
    };
    (0..MAX_GROUP)
        .map(|i| Submission {
            base: base.clone(),
            request: TransactionRequest {
                request_id: format!("wide/{i}"),
                conditions: vec![],
                mutations: (0..qoredb::MAX_MUTATIONS)
                    .map(|j| Mutation {
                        entity: format!("lots/{i}/{j:03}"),
                        event_time: Some(5),
                        operation: Operation::Put {
                            payload: "v".into(),
                        },
                    })
                    .collect(),
            },
        })
        .collect()
}

pub(super) fn interrupt_as(path: &Path, stage: &str, action: &str) {
    child_output(path, stage, action);
}

pub(super) fn measured_stage(path: &Path, action: &str) -> serde_json::Value {
    let output = child_output(path, "staged", action);
    let log = String::from_utf8(output.stdout).unwrap();
    let counters = log
        .lines()
        .find_map(|line| line.strip_prefix("Keel staged work: "))
        .unwrap();
    serde_json::from_str(counters).unwrap()
}

fn child_output(path: &Path, stage: &str, action: &str) -> std::process::Output {
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .args([
            "--exact",
            "next::crash::process_loss_keeps_whole_publication_and_reclaims_only_inactive_paths",
            "--nocapture",
        ])
        .env("QOREDB_KEEL_CHILD_ROOT", path)
        .env("QOREDB_KEEL_CHILD_STOP", stage)
        .env("QOREDB_KEEL_CHILD_ACTION", action);
    let result = child.output().unwrap();
    assert_eq!(result.status.code(), Some(91), "{stage}: {result:?}");
    result
}

pub(super) fn seed(path: &Path, index: IndexLayout) -> (Pin, Decision) {
    let mut engine = Engine::create_with_index(Layout::local(path), index).unwrap();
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
    for mode in [
        IndexLayout::Loose,
        IndexLayout::Compact,
        IndexLayout::Paired,
        IndexLayout::Darn,
    ] {
        let mut stages = vec![
            "planned",
            "partial",
            "staged",
            "renamed",
            "selected",
            "retiring",
            "before-ack",
        ];
        if mode.banked() {
            stages.extend([
                "torn-bank",
                "index-span",
                "bank-written",
                "before-index-sync",
                "after-index-sync",
            ]);
        }
        for replacing in [false, true] {
            for &stage in &stages {
                let tmp = tempfile::tempdir().unwrap();
                let path = tmp.path().join("db");
                let (pin, initial) = seed(&path, mode);
                let old = inventory(&path);
                interrupt(&path, stage, replacing);
                let committed = matches!(stage, "renamed" | "selected" | "retiring" | "before-ack");
                let mut engine = Engine::open(&path).unwrap();
                assert_eq!(engine.index_layout(), mode);
                assert_eq!(engine.work().rolled_back_switches, u64::from(!committed));
                assert_eq!(
                    engine.work().recovered_switches,
                    u64::from(committed && stage != "before-ack")
                );
                if committed && stage != "before-ack" {
                    assert_eq!(engine.work().index_retired, if replacing { 1 } else { 3 });
                    assert!(engine.work().index_retired_bytes > 0);
                }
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
}

#[test]
fn ambiguous_or_damaged_switch_is_never_shortened() {
    for damage in ["CURRENT", "PENDING", "hot", "index"] {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("db");
        seed(&home, IndexLayout::Loose);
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
