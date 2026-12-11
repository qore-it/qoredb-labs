use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use super::super::{CheckpointCrash, CheckpointStore, JournalEncoding};
use super::state;
use super::support;
use crate::Selector;

const CHILD_ENV: &str = "QOREDB_CHECKPOINT_CHILD";
const ROOT_ENV: &str = "QOREDB_CHECKPOINT_ROOT";

fn child_context() -> Option<PathBuf> {
    std::env::var_os(CHILD_ENV)?;
    Some(PathBuf::from(
        std::env::var_os(ROOT_ENV).expect("checkpoint child root env"),
    ))
}

/// Runs inside the spawned libtest child. Publication hooks abort only after
/// the staged object (delta or checkpoint image) is synced.
fn run_child(point: CheckpointCrash, root: &Path, encoding: JournalEncoding) -> ! {
    let mut store = CheckpointStore::open(root, support::options()).expect("child open");
    store.set_journal_encoding(encoding);
    super::super::arm_crash(point);
    match point {
        CheckpointCrash::AfterFirstGroupDelta | CheckpointCrash::DuringJournalBundle => {
            unreachable!("pair-specific crash")
        }
        CheckpointCrash::BeforeTip | CheckpointCrash::AfterTip => {
            let _ = store.commit(&support::crash_request());
        }
        CheckpointCrash::BeforeCheckpoint | CheckpointCrash::AfterCheckpoint => {
            store
                .commit(&support::pre_request())
                .expect("pre-checkpoint request");
            let _ = store.checkpoint();
        }
    }
    panic!("checkpoint crash point did not abort");
}

fn spawn_child(test: &str, root: &Path) -> (ExitStatus, String) {
    let output = Command::new(std::env::current_exe().expect("test executable"))
        .arg("--exact")
        .arg(test)
        .arg("--nocapture")
        .env(CHILD_ENV, "1")
        .env(ROOT_ENV, root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn libtest checkpoint child");
    let mut log = String::from_utf8_lossy(&output.stdout).into_owned();
    log.push_str(&String::from_utf8_lossy(&output.stderr));
    (output.status, log)
}

fn assert_aborted(status: ExitStatus, test: &str, log: &str) {
    assert_eq!(
        status.signal(),
        Some(6),
        "{test} must die by SIGABRT, status={status:?}, child output:\n{log}"
    );
}

/// Seeds generation zero, spawns the child that reaches `point`, then opens
/// the root and checks the actual publication point.
fn crash_case(point: CheckpointCrash, test: &'static str, encoding: JournalEncoding) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let baseline = {
        let store = support::seed(&root, support::SEED_COUNT);
        let captured = state::capture(&store, &root);
        assert_eq!(captured.info.head, support::SEED_COUNT);
        captured
    };

    let (status, log) = spawn_child(test, &root);
    assert_aborted(status, test, &log);
    if encoding == JournalEncoding::Lossless {
        let bytes = std::fs::read(support::delta_path(&root, 1)).expect("staged lossless delta");
        assert!(
            crate::frame::declared_size(&bytes).expect("lossless envelope") > bytes.len(),
            "the published or staged record must actually be compressed"
        );
    }

    let mut store = CheckpointStore::open(&root, support::options()).expect("reopen after crash");
    let info = store.info().expect("info after crash");
    assert_eq!(
        info.store_id, baseline.info.store_id,
        "the reopened root must keep its identity"
    );

    match point {
        CheckpointCrash::AfterFirstGroupDelta | CheckpointCrash::DuringJournalBundle => {
            unreachable!("pair-specific crash")
        }
        CheckpointCrash::BeforeTip | CheckpointCrash::AfterTip => {
            let published = matches!(point, CheckpointCrash::AfterTip);
            assert_eq!(
                info.head,
                if published {
                    support::SEED_COUNT + 1
                } else {
                    support::SEED_COUNT
                },
                "head must match the journal-tip publication point"
            );
            assert_eq!(
                state::capture_cut(&store, support::SEED_COUNT),
                baseline.head,
                "the prior committed view must be unchanged"
            );
            let cut = store.pin(None).expect("pin after crash");
            if published {
                assert_eq!(
                    support::payload(&support::visible(
                        &store,
                        cut,
                        "crash-alpha",
                        Selector::Latest
                    )),
                    "crash-v1"
                );
                assert_eq!(
                    support::payload(&support::visible(
                        &store,
                        cut,
                        "crash-bravo",
                        Selector::Latest
                    )),
                    "crash-v2"
                );
            } else {
                assert!(
                    store
                        .point(cut, "crash-alpha", Selector::Latest)
                        .expect("unpublished point")
                        .is_none(),
                    "an unpublished tip must be invisible"
                );
            }

            let receipt = store
                .commit(&support::crash_request())
                .expect("retry the same intent");
            assert_eq!(
                receipt.sequence,
                support::SEED_COUNT + 1,
                "the retry must reuse the next sequence"
            );
            assert_eq!(receipt.events, 2);
            assert_eq!(
                store
                    .commit(&support::crash_request())
                    .expect("idempotent retry"),
                receipt,
                "replayed requests must keep their receipts"
            );
            assert_eq!(
                store.info().expect("final info").head,
                support::SEED_COUNT + 1
            );
            println!(
                "checkpoint crash evidence: point={} encoding={encoding:?} published={published} head={} retry_sequence={}",
                if published { "after-tip" } else { "before-tip" },
                store.info().expect("final info").head,
                receipt.sequence
            );
        }
        CheckpointCrash::BeforeCheckpoint | CheckpointCrash::AfterCheckpoint => {
            let selected = matches!(point, CheckpointCrash::AfterCheckpoint);
            assert_eq!(
                info.head,
                support::SEED_COUNT + 1,
                "checkpoint creation must not advance the journal decision"
            );
            assert_eq!(
                state::capture_cut(&store, support::SEED_COUNT),
                baseline.head,
                "the pre-checkpoint committed view must be unchanged"
            );
            let cut = store.pin(None).expect("pin pre-checkpoint tail");
            assert_eq!(
                support::payload(&support::visible(&store, cut, "pre-key", Selector::Latest)),
                "pre-value"
            );
            assert_eq!(
                support::visible(&store, cut, "pre-key", Selector::Latest)
                    .id
                    .transaction,
                support::SEED_COUNT + 1
            );

            let receipt = store
                .commit(&support::pre_request())
                .expect("replayed request keeps its receipt");
            assert_eq!(receipt.sequence, support::SEED_COUNT + 1);
            assert_eq!(
                store
                    .commit(&support::pre_request())
                    .expect("idempotent retry"),
                receipt
            );

            let work = store.recovery_work();
            if selected {
                assert_eq!(
                    work.checkpoint_generation, 1,
                    "the published checkpoint must be selected"
                );
                assert_eq!(work.newest_generation, 1);
                assert_eq!(work.replayed_records, 0);
                assert_eq!(
                    work.checkpoint_file_bytes,
                    support::checkpoint_len(&root, 1),
                    "the selected checkpoint size must be reported"
                );
            } else {
                assert_eq!(
                    work.checkpoint_generation, 0,
                    "an unpublished checkpoint must be ignored"
                );
                assert_eq!(work.newest_generation, 0);
                assert_eq!(
                    work.replayed_records, 1,
                    "the staged journal record must replay from generation zero"
                );
                assert_eq!(
                    work.checkpoint_file_bytes,
                    support::checkpoint_len(&root, 0)
                );
            }
            println!(
                "checkpoint crash evidence: point={} encoding={encoding:?} selected_generation={} head={} replayed_records={}",
                if selected {
                    "after-checkpoint"
                } else {
                    "before-checkpoint"
                },
                work.checkpoint_generation,
                store.info().expect("final info").head,
                work.replayed_records
            );
        }
    }
}

pub(super) fn commit_crash(point: CheckpointCrash, test: &'static str) {
    with_encoding(point, test, JournalEncoding::Raw);
}

pub(super) fn checkpoint_crash(point: CheckpointCrash, test: &'static str) {
    with_encoding(point, test, JournalEncoding::Raw);
}

pub(super) fn with_encoding(point: CheckpointCrash, test: &'static str, encoding: JournalEncoding) {
    if let Some(root) = child_context() {
        run_child(point, &root, encoding);
    }
    crash_case(point, test, encoding);
}
