use std::fs;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use super::super::super::{CheckpointCrash, CheckpointStore, JournalEncoding};
use super::super::{state, support};
use crate::Selector;

const CHILD_ENV: &str = "QOREDB_CHECKPOINT_BUNDLE_CHILD";
const ROOT_ENV: &str = "QOREDB_CHECKPOINT_BUNDLE_ROOT";
const POINT_ENV: &str = "QOREDB_CHECKPOINT_BUNDLE_POINT";

fn token(point: CheckpointCrash) -> &'static str {
    match point {
        CheckpointCrash::DuringJournalBundle => "during-journal-bundle",
        CheckpointCrash::BeforeTip => "before-tip",
        CheckpointCrash::AfterTip => "after-tip",
        _ => panic!("bundle crash harness received a different point"),
    }
}

fn child_point() -> Option<CheckpointCrash> {
    std::env::var_os(CHILD_ENV)?;
    let token = std::env::var(POINT_ENV).expect("bundle crash point env");
    Some(match token.as_str() {
        "during-journal-bundle" => CheckpointCrash::DuringJournalBundle,
        "before-tip" => CheckpointCrash::BeforeTip,
        "after-tip" => CheckpointCrash::AfterTip,
        other => panic!("unknown bundle crash point {other}"),
    })
}

/// Runs inside the spawned libtest child. Aborts at the armed durable point.
fn run_child(point: CheckpointCrash, root: &Path) -> ! {
    let mut store = CheckpointStore::open(root, support::options()).expect("child open");
    store.set_journal_encoding(JournalEncoding::Lossless);
    super::super::super::arm_crash(point);
    let _ = store.commit_bundled_pair(&support::cap_request(50), &support::cap_request(51));
    panic!("bundle crash point did not abort");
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
        .expect("spawn libtest bundle child");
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

/// Seeds two generations, aborts a bundled-pair child at `point`, then proves
/// the actual aliases, the durable root tip and the older-anchor recovery.
fn crash_case(point: CheckpointCrash, test: &'static str) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let prepared = support::seed_tail(&root, support::SEED_COUNT);
    let support::SeededTail { store, head, .. } = prepared;
    let baseline = state::capture(&store, &root);
    let old_cut = state::capture_cut(&store, head);
    let tip_before = super::root_tip(&root);
    assert_eq!(tip_before, support::TAIL_DECISIONS);
    drop(store);

    let (status, log) = spawn_child(test, &root, token(point));
    assert_aborted(status, test, &log);

    let first_path = support::delta_path(&root, tip_before + 1);
    let second_path = support::delta_path(&root, tip_before + 2);
    let staged_bytes: u64;
    let crash_aliases = match point {
        CheckpointCrash::DuringJournalBundle => {
            assert!(
                first_path.is_file(),
                "the mid-write abort must leave the first bundle slot"
            );
            let partial = fs::metadata(&first_path)
                .expect("partial bundle metadata")
                .len();
            assert!(
                partial > super::super::super::disk::BUNDLE_HEADER_BYTES,
                "the first slot must hold the header and first member bytes"
            );
            assert!(
                !second_path.exists(),
                "the mid-write abort must not link the second alias"
            );
            staged_bytes = partial;
            1
        }
        CheckpointCrash::BeforeTip | CheckpointCrash::AfterTip => {
            assert!(
                first_path.is_file() && second_path.is_file(),
                "a complete bundle must leave both adjacent delta names"
            );
            super::assert_same_inode(&first_path, &second_path);
            let complete = fs::metadata(&first_path).expect("bundle metadata").len();
            let sizes = super::super::super::disk::bundle_replay_sizes(&root, tip_before + 1)
                .expect("complete bundle framing");
            assert_eq!(
                sizes[0] + sizes[1] - super::super::super::disk::BUNDLE_HEADER_BYTES,
                complete,
                "the header, both member lengths and the file length must agree"
            );
            staged_bytes = complete;
            2
        }
        _ => panic!("bundle crash case received a different point"),
    };

    let published = matches!(point, CheckpointCrash::AfterTip);
    let expected_tip = tip_before + if published { 2 } else { 0 };
    let crash_head = if published { head + 2 } else { head };
    assert_eq!(
        super::root_tip(&root),
        expected_tip,
        "the root tip must match the bundled publication point"
    );
    assert_eq!(
        super::root_head(&root),
        crash_head,
        "the root head must match the bundled publication point"
    );

    let mut store = CheckpointStore::open(&root, support::options()).expect("reopen after crash");
    let info = store.info().expect("info after crash");
    assert_eq!(info.store_id, baseline.info.store_id);
    assert_eq!(info.head, crash_head);
    assert_eq!(
        state::capture_cut(&store, head),
        old_cut,
        "the pre-bundle cut must keep its pinned reads and feed"
    );
    let cut = store.pin(None).expect("pin after crash");
    for (entity, payload) in [("cap-key-50", "v50"), ("cap-key-51", "v51")] {
        let visible = store
            .point(cut, entity, Selector::Latest)
            .expect("post-crash point");
        if published {
            assert_eq!(
                support::payload(&visible.expect("published bundle member")),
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
        "only a published bundle replays above the newest checkpoint"
    );

    let first = support::cap_request(50);
    let second = support::cap_request(51);
    let receipts = store
        .commit_bundled_pair(&first, &second)
        .expect("the bundle retries from the staged slots");
    assert_eq!(receipts[0].sequence, head + 1);
    assert_eq!(receipts[1].sequence, head + 2);
    assert_eq!(receipts[0].events, 1);
    assert_eq!(receipts[1].events, 1);
    assert_eq!(
        store.commit(&first).expect("individual first retry"),
        receipts[0]
    );
    assert_eq!(
        store.commit(&second).expect("individual second retry"),
        receipts[1]
    );
    assert_eq!(
        store
            .commit_bundled_pair(&first, &second)
            .expect("paired retry"),
        receipts
    );
    assert_eq!(store.info().expect("post-retry info").head, head + 2);

    assert!(
        first_path.is_file() && second_path.is_file(),
        "the retry must republish both adjacent delta names"
    );
    let (device, inode) = super::assert_same_inode(&first_path, &second_path);
    let bundle_bytes = fs::metadata(&first_path)
        .expect("final bundle metadata")
        .len();
    if matches!(point, CheckpointCrash::DuringJournalBundle) {
        assert!(
            staged_bytes < bundle_bytes,
            "the mid-write abort must leave fewer than the complete bundle bytes"
        );
    }

    let final_cut = store.pin(None).expect("final cut");
    let feed = state::feed_rows(&store, final_cut);
    assert_eq!(feed.len() as u64, head + 2);
    assert_eq!(feed[feed.len() - 2].1, "cap-50");
    assert_eq!(feed[feed.len() - 1].1, "cap-51");
    let recovered = state::capture(&store, &root);
    drop(store);

    let newest = support::checkpoint_path(&root, 1);
    fs::remove_file(&newest).expect("remove the newest checkpoint");
    let mut store =
        CheckpointStore::open(&root, support::options()).expect("open from the older anchor");
    let fallback = store.recovery_work();
    assert_eq!(fallback.checkpoint_generation, 0);
    assert_eq!(
        fallback.replayed_records,
        tip_before + 2,
        "the older generation replays the exact bundled prefix"
    );
    assert_eq!(state::capture(&store, &root), recovered);
    assert_eq!(state::capture_cut(&store, head), old_cut);
    assert_eq!(
        store
            .commit_bundled_pair(&first, &second)
            .expect("paired retry after fallback"),
        receipts
    );
    println!(
        "journal bundle crash evidence: point={} header_bytes={} crash_aliases={} staged_bytes={} bundle_bytes={} dev={} inode={} published={} root_tip={} crash_head={} replayed={} fallback_generation={} fallback_replayed={} first_sequence={} second_sequence={}",
        token(point),
        super::super::super::disk::BUNDLE_HEADER_BYTES,
        crash_aliases,
        staged_bytes,
        bundle_bytes,
        device,
        inode,
        published,
        expected_tip,
        crash_head,
        work.replayed_records,
        fallback.checkpoint_generation,
        fallback.replayed_records,
        receipts[0].sequence,
        receipts[1].sequence
    );
}

pub(super) fn case(point: CheckpointCrash, test: &'static str) {
    if let Some(point) = child_point() {
        let root = PathBuf::from(std::env::var_os(ROOT_ENV).expect("bundle child root env"));
        run_child(point, &root);
    }
    crash_case(point, test);
}
