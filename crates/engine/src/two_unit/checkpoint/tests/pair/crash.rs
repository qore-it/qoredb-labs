use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::super::super::{CheckpointCrash, CheckpointStore, JournalEncoding};
use super::super::{state, support};
use crate::Selector;

const CHILD_ENV: &str = "QOREDB_CHECKPOINT_PAIR_CHILD";
const ROOT_ENV: &str = "QOREDB_CHECKPOINT_PAIR_ROOT";
const POINT_ENV: &str = "QOREDB_CHECKPOINT_PAIR_POINT";

fn token(point: CheckpointCrash) -> &'static str {
    match point {
        CheckpointCrash::AfterFirstGroupDelta => "after-first-group-delta",
        CheckpointCrash::BeforeTip => "before-tip",
        CheckpointCrash::AfterTip => "after-tip",
        _ => panic!("pair crash harness received a single-decision point"),
    }
}

fn child_point() -> Option<CheckpointCrash> {
    std::env::var_os(CHILD_ENV)?;
    let token = std::env::var(POINT_ENV).expect("pair crash point env");
    Some(match token.as_str() {
        "after-first-group-delta" => CheckpointCrash::AfterFirstGroupDelta,
        "before-tip" => CheckpointCrash::BeforeTip,
        "after-tip" => CheckpointCrash::AfterTip,
        other => panic!("unknown pair crash point {other}"),
    })
}

/// Runs inside the spawned libtest child. Aborts at the armed durable point.
fn run_child(point: CheckpointCrash, root: &Path) -> ! {
    let mut store = CheckpointStore::open(root, support::options()).expect("child open");
    store.set_journal_encoding(JournalEncoding::Lossless);
    super::super::super::arm_crash(point);
    let _ = store.commit_pair(&support::cap_request(50), &support::cap_request(51));
    panic!("pair crash point did not abort");
}

fn spawn_child(test: &str, root: &Path, point: &str) -> (std::process::ExitStatus, String) {
    let output = Command::new(std::env::current_exe().expect("test executable"))
        .arg("--exact")
        .arg(test)
        .arg("--nocapture")
        .env(CHILD_ENV, "1")
        .env(ROOT_ENV, root)
        .env(POINT_ENV, point)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn libtest pair child");
    let mut log = String::from_utf8_lossy(&output.stdout).into_owned();
    log.push_str(&String::from_utf8_lossy(&output.stderr));
    (output.status, log)
}

fn assert_aborted(status: std::process::ExitStatus, test: &str, log: &str) {
    assert_eq!(
        status.signal(),
        Some(6),
        "{test} must die by SIGABRT, status={status:?}, child output:\n{log}"
    );
}

/// Seeds two generations, aborts a pair child at `point`, then proves the
/// actual delta files, the durable root tip and the older-anchor recovery.
fn crash_case(point: CheckpointCrash, test: &'static str) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let prepared = support::seed_tail(&root, support::SEED_COUNT);
    let support::SeededTail { store, head, .. } = prepared;
    let baseline = state::capture(&store, &root);
    let old_cut = state::capture_cut(&store, head);
    let before_deltas = support::delta_paths(&root, head);
    let tip_before = super::root_tip(&root);
    assert_eq!(tip_before, support::TAIL_DECISIONS);
    drop(store);

    let (status, log) = spawn_child(test, &root, token(point));
    assert_aborted(status, test, &log);

    let after_deltas = support::delta_paths(&root, head);
    let staged: Vec<_> = after_deltas
        .iter()
        .filter(|path| !before_deltas.contains(path))
        .collect();
    let expected_staged = match point {
        CheckpointCrash::AfterFirstGroupDelta => 1,
        CheckpointCrash::BeforeTip | CheckpointCrash::AfterTip => 2,
        _ => panic!("pair crash case received a different point"),
    };
    assert_eq!(
        staged.len(),
        expected_staged,
        "the crash point must leave exactly the durable deltas"
    );
    assert!(support::delta_path(&root, tip_before + 1).is_file());
    if expected_staged == 1 {
        assert!(
            !support::delta_path(&root, tip_before + 2).exists(),
            "no second delta may exist after the first delta point"
        );
    }
    let first_delta =
        std::fs::read(support::delta_path(&root, tip_before + 1)).expect("first durable delta");
    assert!(
        crate::frame::declared_size(&first_delta).expect("lossless envelope") > first_delta.len(),
        "the durable first delta must be compressed"
    );

    let published = matches!(point, CheckpointCrash::AfterTip);
    let expected_tip = tip_before + if published { 2 } else { 0 };
    assert_eq!(
        super::root_tip(&root),
        expected_tip,
        "the root tip must match the pair publication point"
    );
    assert_eq!(
        super::root_head(&root),
        if published { head + 2 } else { head },
        "the root head must match the pair publication point"
    );

    let mut store = CheckpointStore::open(&root, support::options()).expect("reopen after crash");
    let info = store.info().expect("info after crash");
    assert_eq!(info.store_id, baseline.info.store_id);
    assert_eq!(info.head, if published { head + 2 } else { head });
    assert_eq!(
        state::capture_cut(&store, head),
        old_cut,
        "the pre-pair cut must keep its pinned reads and feed"
    );
    let cut = store.pin(None).expect("pin after crash");
    for (entity, payload) in [("cap-key-50", "v50"), ("cap-key-51", "v51")] {
        let visible = store
            .point(cut, entity, Selector::Latest)
            .expect("post-crash point");
        if published {
            assert_eq!(
                support::payload(&visible.expect("published pair version")),
                payload
            );
        } else {
            assert!(visible.is_none(), "{entity} must stay invisible");
        }
    }
    let work = store.recovery_work();
    assert_eq!(work.checkpoint_generation, 1);
    assert_eq!(
        work.replayed_records,
        if published { 2 } else { 0 },
        "only a published pair replays above the newest checkpoint"
    );

    let first = support::cap_request(50);
    let second = support::cap_request(51);
    let first_receipt = store.commit(&first).expect("individual first retry");
    let second_receipt = store.commit(&second).expect("individual second retry");
    assert_eq!(first_receipt.sequence, head + 1);
    assert_eq!(second_receipt.sequence, head + 2);
    assert_eq!(
        store.commit_pair(&first, &second).expect("paired retry"),
        [first_receipt, second_receipt]
    );
    assert_eq!(store.info().expect("post-retry info").head, head + 2);
    let final_cut = store.pin(None).expect("final cut");
    let feed = state::feed_rows(&store, final_cut);
    assert_eq!(feed.len() as u64, head + 2);
    assert_eq!(feed[feed.len() - 2].1, "cap-50");
    assert_eq!(feed[feed.len() - 1].1, "cap-51");
    let recovered = state::capture(&store, &root);
    drop(store);

    let newest = support::checkpoint_path(&root, 1);
    std::fs::remove_file(&newest).expect("remove the newest checkpoint");
    let mut store =
        CheckpointStore::open(&root, support::options()).expect("open from the older anchor");
    let fallback = store.recovery_work();
    assert_eq!(fallback.checkpoint_generation, 0);
    assert_eq!(fallback.replayed_records, tip_before + 2);
    assert_eq!(state::capture(&store, &root), recovered);
    assert_eq!(state::capture_cut(&store, head), old_cut);
    assert_eq!(
        store
            .commit_pair(&first, &second)
            .expect("paired retry after fallback"),
        [first_receipt, second_receipt]
    );
    println!(
        "group crash evidence: point={} root_tip={} staged_deltas={} published={} crash_head={} final_head={} replayed={} fallback_replayed={} first_sequence={} second_sequence={}",
        token(point),
        expected_tip,
        staged.len(),
        published,
        if published { head + 2 } else { head },
        store.info().expect("final info").head,
        work.replayed_records,
        fallback.replayed_records,
        first_receipt.sequence,
        second_receipt.sequence
    );
}

pub(super) fn case(point: CheckpointCrash, test: &'static str) {
    if let Some(point) = child_point() {
        let root = PathBuf::from(std::env::var_os(ROOT_ENV).expect("pair child root env"));
        run_child(point, &root);
    }
    crash_case(point, test);
}
