use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use super::super::{FusedCrash, FusedStore};
use super::support;
use crate::Selector;

const CHILD_ENV: &str = "QOREDB_FUSED_CHILD";
const ROOT_ENV: &str = "QOREDB_FUSED_ROOT";
const POINT_ENV: &str = "QOREDB_FUSED_POINT";

fn token(point: FusedCrash) -> &'static str {
    match point {
        FusedCrash::DuringBody => "during-body",
        FusedCrash::BeforeWitness => "before-witness",
        FusedCrash::AfterFirstWitness => "after-first-witness",
        FusedCrash::AfterSync => "after-sync",
        FusedCrash::BeforeCheckpoint => "before-checkpoint",
        FusedCrash::AfterCheckpoint => "after-checkpoint",
    }
}

fn child_point() -> Option<FusedCrash> {
    std::env::var_os(CHILD_ENV)?;
    let token = std::env::var(POINT_ENV).expect("fused crash point env");
    Some(match token.as_str() {
        "during-body" => FusedCrash::DuringBody,
        "before-witness" => FusedCrash::BeforeWitness,
        "after-first-witness" => FusedCrash::AfterFirstWitness,
        "after-sync" => FusedCrash::AfterSync,
        "before-checkpoint" => FusedCrash::BeforeCheckpoint,
        "after-checkpoint" => FusedCrash::AfterCheckpoint,
        other => panic!("unknown fused crash point {other}"),
    })
}

/// Runs inside the spawned libtest child and aborts at the armed point.
fn run_child(point: FusedCrash, root: &Path, single: bool) -> ! {
    let mut store = FusedStore::open(root, support::options()).expect("fused child open");
    let (first, second) = support::pair(50, 51);
    match point {
        FusedCrash::BeforeCheckpoint | FusedCrash::AfterCheckpoint => {
            store
                .commit_pair(&first, &second)
                .expect("pre-checkpoint pair");
            super::super::arm_crash(point);
            let _ = store.checkpoint();
        }
        _ => {
            super::super::arm_crash(point);
            if single {
                let _ = store.commit(&support::even_request(50));
            } else {
                let _ = store.commit_pair(&first, &second);
            }
        }
    }
    panic!("fused crash point did not abort");
}

fn spawn_child(test: &str, root: &Path, point: &str) -> (ExitStatus, String) {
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
        .expect("spawn fused libtest child");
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

/// Seeds three replacements, aborts a publication child at `point`, then proves
/// which durable witnesses survive and that exact retries stay stable.
fn crash_case(point: FusedCrash, test: &'static str, single: bool) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("fused");
    let store = support::seed_rotated(&root);
    let floor = store.state.floor().through;
    assert_eq!(floor, 6);
    let seed_cut = support::capture_cut(support::View::Fused(&store), support::SEED);
    let old_cut = support::capture_cut(support::View::Fused(&store), 2);
    let tip_before = store.state.tip;
    let tail_cut = support::capture_cut(support::View::Fused(&store), tip_before);
    let witnesses_before = store.lane.active(floor).expect("baseline witnesses").len();
    assert_eq!(
        witnesses_before, 1,
        "the retained pair is the baseline witness"
    );
    let lane_before = support::lane_len(&root);
    drop(store);

    let (status, log) = spawn_child(test, &root, token(point));
    assert_aborted(status, test, &log);
    let lane_after = support::lane_len(&root);

    let mut store = FusedStore::open(&root, support::options()).expect("reopen after fused crash");
    let info = store.info().expect("info after crash");
    let work = store.recovery_work();
    let decisions = if single { 1 } else { 2 };
    let published = matches!(
        point,
        FusedCrash::AfterFirstWitness
            | FusedCrash::AfterSync
            | FusedCrash::BeforeCheckpoint
            | FusedCrash::AfterCheckpoint
    );
    let expected_head = tip_before + if published { decisions } else { 0 };
    assert_eq!(
        info.head, expected_head,
        "recovered head must match the durable witness point"
    );
    assert_eq!(
        work.checkpoint_generation,
        if matches!(point, FusedCrash::AfterCheckpoint) {
            4
        } else {
            3
        },
        "only a published checkpoint root selects the new generation"
    );
    let expected_replay = if published && !matches!(point, FusedCrash::AfterCheckpoint) {
        decisions
    } else {
        0
    };
    assert_eq!(
        work.replayed_records, expected_replay,
        "replay counts logical decisions above the selected checkpoint"
    );
    assert_eq!(
        support::capture_cut(support::View::Fused(&store), 2),
        old_cut,
        "the pre-crash pinned cut must be unchanged"
    );
    assert_eq!(
        support::capture_cut(support::View::Fused(&store), support::SEED),
        seed_cut,
        "the seed cut must be unchanged"
    );
    assert_eq!(
        support::capture_cut(support::View::Fused(&store), tip_before),
        tail_cut,
        "the pre-crash tail cut must be unchanged"
    );

    let cut = store.pin(None).expect("pin after crash");
    let even = store
        .point(cut, "b-even-050", Selector::Latest)
        .expect("post-crash even point");
    if published {
        assert_eq!(
            support::payload(&even.expect("published even version")),
            "even-value-50"
        );
    } else {
        assert!(even.is_none(), "an unwitnessed body must stay invisible");
    }
    if !single {
        let odd = store
            .point(cut, "a-odd-051", Selector::Latest)
            .expect("post-crash odd point");
        if published {
            assert_eq!(
                support::payload(&odd.expect("published odd version")),
                "odd-value-51"
            );
        } else {
            assert!(odd.is_none(), "an unwitnessed odd body must stay invisible");
        }
    }
    let witnesses_after = store.lane.active(floor).expect("recovered witnesses").len();
    assert_eq!(
        witnesses_after,
        if published { 2 } else { 1 },
        "the lane must expose exactly the durable publications"
    );

    let (first, second) = support::pair(50, 51);
    let (first_sequence, second_sequence) = if single {
        let receipt = store
            .commit(&support::even_request(50))
            .expect("single retry");
        assert_eq!(receipt.sequence, tip_before + 1);
        assert_eq!(
            store
                .commit(&support::even_request(50))
                .expect("single exact retry"),
            receipt
        );
        (receipt.sequence, receipt.sequence)
    } else {
        let first_receipt = store.commit(&first).expect("first retry");
        let second_receipt = store.commit(&second).expect("second retry");
        assert_eq!(first_receipt.sequence, tip_before + 1);
        assert_eq!(second_receipt.sequence, tip_before + 2);
        assert_eq!(
            store
                .commit_pair(&first, &second)
                .expect("paired exact retry"),
            [first_receipt, second_receipt]
        );
        assert_eq!(
            store.commit(&first).expect("first exact retry"),
            first_receipt
        );
        (first_receipt.sequence, second_receipt.sequence)
    };
    assert_eq!(
        store.info().expect("final info").head,
        tip_before + decisions,
        "both the recovered pair and its retry span one whole publication"
    );
    println!(
        "fused crash evidence: point={} single={} staged_body_bytes={} witnesses_before={} witnesses_after={} published={} head={} replayed={} selected_generation={} first_sequence={} second_sequence={}",
        token(point),
        single,
        lane_after.saturating_sub(lane_before),
        witnesses_before,
        witnesses_after,
        published,
        expected_head,
        work.replayed_records,
        work.checkpoint_generation,
        first_sequence,
        second_sequence
    );
}

pub(super) fn case(point: FusedCrash, test: &'static str, single: bool) {
    if let Some(point) = child_point() {
        let root = PathBuf::from(std::env::var_os(ROOT_ENV).expect("fused child root env"));
        run_child(point, &root, single);
    }
    crash_case(point, test, single);
}

/// A witnessed publication must survive losing the newest replacement: the
/// older anchor replays the whole prefix and keeps the exact receipts.
pub(super) fn fallback_case(test: &'static str) {
    let point = FusedCrash::AfterSync;
    if let Some(point) = child_point() {
        let root = PathBuf::from(std::env::var_os(ROOT_ENV).expect("fused child root env"));
        run_child(point, &root, false);
    }

    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("fused");
    let store = support::seed_rotated(&root);
    let newest = store.state.newest.generation;
    assert_eq!(newest, 3);
    drop(store);

    let (status, log) = spawn_child(test, &root, token(point));
    assert_aborted(status, test, &log);

    let (first, second) = support::pair(50, 51);
    let mut store = FusedStore::open(&root, support::options()).expect("reopen the crashed store");
    assert_eq!(store.info().expect("crashed info").head, 10);
    let paired = store
        .commit_pair(&first, &second)
        .expect("exact retry before the fallback");
    let recovered = support::capture(&store);
    drop(store);

    support::remove_checkpoint(&root, newest).expect("remove the newest replacement");
    let mut store =
        FusedStore::open(&root, support::options()).expect("open from the older replacement");
    let work = store.recovery_work();
    assert_eq!(work.checkpoint_generation, newest - 1);
    assert_eq!(
        work.replayed_records, 4,
        "the older anchor replays both retained pairs"
    );
    assert_eq!(store.info().expect("fallback info").head, 10);
    assert_eq!(
        support::capture(&store),
        recovered,
        "the whole acknowledged prefix must survive the newer replacement loss"
    );
    assert_eq!(
        store
            .commit_pair(&first, &second)
            .expect("exact retry after the fallback"),
        paired
    );
    println!(
        "fused crash evidence: point=after-sync fallback_generation={} newest_removed={} replayed={} head={} prefix_matches=true exact_retry=true",
        work.checkpoint_generation,
        newest,
        work.replayed_records,
        store.info().expect("final fallback info").head
    );
}
