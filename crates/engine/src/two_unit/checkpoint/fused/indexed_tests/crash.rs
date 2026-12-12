use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use super::super::{FusedCrash, FusedStore};
use super::support;
use crate::Selector;

const CHILD_ENV: &str = "QOREDB_INDEXED_CHILD";
const ROOT_ENV: &str = "QOREDB_INDEXED_ROOT";
const POINT_ENV: &str = "QOREDB_INDEXED_POINT";

fn token(point: FusedCrash) -> &'static str {
    match point {
        FusedCrash::BeforeCheckpoint => "before-checkpoint",
        FusedCrash::AfterCheckpoint => "after-checkpoint",
        other => panic!("indexed crash test cannot use {other:?}"),
    }
}

fn child_point() -> Option<FusedCrash> {
    std::env::var_os(CHILD_ENV)?;
    match std::env::var(POINT_ENV)
        .expect("indexed crash point env")
        .as_str()
    {
        "before-checkpoint" => Some(FusedCrash::BeforeCheckpoint),
        "after-checkpoint" => Some(FusedCrash::AfterCheckpoint),
        other => panic!("unknown indexed crash point {other}"),
    }
}

/// Runs inside the spawned libtest child and aborts at the armed point.
fn run_child(point: FusedCrash, root: &Path) -> ! {
    let mut store = FusedStore::open(root, support::options()).expect("indexed child open");
    let (first, second) = support::pair(50, 51);
    store
        .commit_pair(&first, &second)
        .expect("pre-checkpoint pair");
    super::super::arm_crash(point);
    let _ = store.checkpoint();
    panic!("indexed crash point did not abort");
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
        .expect("spawn indexed libtest child");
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

/// Seeds three replacements, aborts a child between the generation write and
/// the root switch (or just after it), then proves which signed indexed
/// generation the reopened store selects and that cuts, feed and retries hold.
pub(super) fn case(point: FusedCrash, test: &'static str) {
    if let Some(point) = child_point() {
        let root = PathBuf::from(std::env::var_os(ROOT_ENV).expect("indexed child root env"));
        run_child(point, &root);
    }
    crash_case(point, test);
}

fn crash_case(point: FusedCrash, test: &'static str) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("indexed");
    let store = support::seed_rotated(&root);
    let tip_before = store.state.tip;
    let newest_before = store.state.newest.generation;
    assert_eq!(newest_before, 3);
    let seed_cut = support::capture_cut(&store, support::SEED);
    let old_cut = support::capture_cut(&store, 2);
    let tail_cut = support::capture_cut(&store, tip_before);
    drop(store);

    let (status, log) = spawn_child(test, &root, token(point));
    assert_aborted(status, test, &log);

    let generation = newest_before + 1;
    let generation_path = support::checkpoint_path(&root, generation);
    let generation_bytes = std::fs::metadata(&generation_path)
        .expect("the indexed generation pack is synced before the root switch")
        .len();
    assert!(
        generation_bytes > support::PAGE,
        "a signed indexed generation carries a header and blocks"
    );

    let published = point == FusedCrash::AfterCheckpoint;
    let mut store =
        FusedStore::open(&root, support::options()).expect("reopen after indexed crash");
    let info = store.info().expect("info after indexed crash");
    let work = store.recovery_work();
    assert_eq!(info.head, tip_before + 2, "the witnessed pair is recovered");
    assert_eq!(
        work.checkpoint_generation,
        if published { generation } else { newest_before },
        "only a published root selects the new signed generation"
    );
    assert_eq!(
        work.replayed_records,
        if published { 0 } else { 2 },
        "the newer anchor needs no replay, the older one replays the pair"
    );
    assert_eq!(
        support::capture_cut(&store, support::SEED),
        seed_cut,
        "the pre-crash seed cut must be unchanged"
    );
    assert_eq!(
        support::capture_cut(&store, 2),
        old_cut,
        "the pre-crash older cut must be unchanged"
    );
    assert_eq!(
        support::capture_cut(&store, tip_before),
        tail_cut,
        "the pre-crash head cut must be unchanged"
    );

    let cut = store.pin(None).expect("pin after indexed crash");
    let even = store
        .point(cut, "b-even-050", Selector::Latest)
        .expect("post-crash even point");
    let odd = store
        .point(cut, "a-odd-051", Selector::Latest)
        .expect("post-crash odd point");
    assert_eq!(
        support::payload(&even.expect("witnessed even version")),
        "even-value-50",
        "the lane witness survives both checkpoint crash points"
    );
    assert_eq!(
        support::payload(&odd.expect("witnessed odd version")),
        "odd-value-51",
        "the lane witness survives both checkpoint crash points"
    );

    let (first, second) = support::pair(50, 51);
    let first_receipt = store.commit(&first).expect("first retry");
    assert_eq!(first_receipt.sequence, tip_before + 1);
    let second_receipt = store.commit(&second).expect("second retry");
    assert_eq!(second_receipt.sequence, tip_before + 2);
    assert_eq!(
        store
            .commit_pair(&first, &second)
            .expect("paired exact retry"),
        [first_receipt, second_receipt]
    );
    assert_eq!(
        store.info().expect("final info").head,
        tip_before + 2,
        "the retry must not advance the acknowledged head"
    );

    if !published {
        // The unwitnessed generation must stay unreachable even when its signed
        // header is damaged: selection is bound to the published root only.
        drop(store);
        support::flip_byte(&generation_path, 0).expect("damage the unreferenced generation header");
        let store = FusedStore::open(&root, support::options())
            .expect("the unreferenced generation must not affect recovery");
        assert_eq!(
            store.recovery_work().checkpoint_generation,
            newest_before,
            "an unreferenced signed generation must never be selected"
        );
        assert_eq!(store.info().expect("info").head, tip_before + 2);
        assert_eq!(support::capture_cut(&store, support::SEED), seed_cut);
    }

    println!(
        "indexed crash evidence: point={} generation={} generation_bytes={} published={} selected_generation={} head={} replayed={} seed_cut_exact=true older_cut_exact=true feed_exact=true exact_retry=true",
        token(point),
        generation,
        generation_bytes,
        published,
        work.checkpoint_generation,
        info.head,
        work.replayed_records,
    );
}
