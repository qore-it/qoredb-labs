use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use super::super::{CheckpointCrash, CheckpointStore, MAX_RECORDS};
use super::{state, support};
use crate::{Error, Selector};

mod crash;

fn root_state(root: &Path) -> serde_json::Value {
    let bytes = fs::read(root.join("root.state")).expect("checkpoint root state");
    let body = bytes
        .get(4..bytes.len().saturating_sub(32))
        .expect("checkpoint root state body");
    serde_json::from_slice(body).expect("checkpoint root state JSON")
}

fn root_tip(root: &Path) -> u64 {
    root_state(root)["tip"].as_u64().expect("root tip")
}

fn root_head(root: &Path) -> u64 {
    root_state(root)["info"]["head"]
        .as_u64()
        .expect("root head")
}

fn tree(root: &Path) -> Vec<(PathBuf, u64)> {
    fn walk(dir: &Path, files: &mut Vec<(PathBuf, u64)>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                walk(&path, files);
            } else {
                files.push((path, meta.len()));
            }
        }
    }
    let mut files = Vec::new();
    walk(root, &mut files);
    files.sort();
    files
}

/// Checks that both delta names resolve to the one bundled inode.
fn assert_same_inode(first: &Path, second: &Path) -> (u64, u64) {
    let first = fs::metadata(first).expect("first bundle alias metadata");
    let second = fs::metadata(second).expect("second bundle alias metadata");
    assert_eq!(
        (first.dev(), first.ino()),
        (second.dev(), second.ino()),
        "both adjacent delta names must be hard links to one bundle inode"
    );
    assert!(
        first.nlink() >= 2,
        "the bundled inode must carry both delta names"
    );
    (first.dev(), first.ino())
}

#[test]
fn bundle_mixed_single_chain_publishes_and_counts_the_cap() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let prepared = support::seed_tail(&root, support::SEED_COUNT);
    let support::SeededTail {
        mut store, head, ..
    } = prepared;
    assert_eq!(head, support::SEED_COUNT + support::TAIL_COMMITS);
    let old_tip = root_tip(&root);
    assert_eq!(old_tip, support::TAIL_DECISIONS);
    let before = state::capture(&store, &root);

    store.set_journal_encoding(super::super::JournalEncoding::Lossless);
    let first = support::cap_request(50);
    let second = support::cap_request(51);
    let bundled = store
        .commit_bundled_pair(&first, &second)
        .expect("one bundled journal publishes both decisions");
    assert_eq!(bundled[0].sequence, head + 1);
    assert_eq!(bundled[1].sequence, head + 2);
    assert_eq!(bundled[0].events, 1);
    assert_eq!(bundled[1].events, 1);
    assert_eq!(store.info().expect("bundled info").head, head + 2);
    assert_eq!(root_head(&root), head + 2);
    assert_eq!(root_tip(&root), old_tip + 2);

    let first_path = support::delta_path(&root, old_tip + 1);
    let second_path = support::delta_path(&root, old_tip + 2);
    let (device, inode) = assert_same_inode(&first_path, &second_path);
    assert_eq!(
        fs::read(&first_path).expect("first alias bytes"),
        fs::read(&second_path).expect("second alias bytes"),
        "both delta names expose the same bundled bytes"
    );
    assert!(
        fs::metadata(&first_path).expect("bundle metadata").len()
            > super::super::disk::BUNDLE_HEADER_BYTES,
        "the bundle must carry the header and both members"
    );

    let older = store.pin(Some(head)).expect("pin the pre-bundle cut");
    for entity in ["cap-key-50", "cap-key-51"] {
        assert!(
            store
                .point(older, entity, Selector::Latest)
                .expect("pre-bundle point")
                .is_none(),
            "{entity} must stay invisible before the shared root"
        );
    }
    let newest = store.pin(None).expect("pin the bundled cut");
    for (entity, payload) in [("cap-key-50", "v50"), ("cap-key-51", "v51")] {
        assert_eq!(
            support::payload(&support::visible(&store, newest, entity, Selector::Latest)),
            payload
        );
    }
    let feed = state::feed_rows(&store, newest);
    assert_eq!(
        feed.len() as u64,
        head + 2,
        "one logical decision per member"
    );
    assert_eq!(feed[feed.len() - 2].0, head + 1);
    assert_eq!(feed[feed.len() - 2].1, "cap-50");
    assert_eq!(feed[feed.len() - 1].0, head + 2);
    assert_eq!(feed[feed.len() - 1].1, "cap-51");

    // One reserved slot is left: a new bundled pair must be refused before
    // any member or alias is staged.
    let before_refusal = tree(&root);
    let root_before = fs::read(root.join("root.state")).expect("root state bytes");
    let error = store
        .commit_bundled_pair(&support::cap_request(52), &support::cap_request(53))
        .expect_err("two reserved slots exceed the older-anchor cap");
    assert!(matches!(error, Error::Limit(_)), "cap refusal: {error:?}");
    assert_eq!(root_tip(&root), old_tip + 2);
    assert_eq!(
        fs::read(root.join("root.state")).expect("root state bytes"),
        root_before
    );
    assert_eq!(
        tree(&root),
        before_refusal,
        "a refused bundle must not write a member, alias or payload fragment"
    );
    assert!(!support::delta_path(&root, old_tip + 3).exists());
    assert!(!support::delta_path(&root, old_tip + 4).exists());

    // The final reserved slot is a legacy single record after the bundle.
    let last_request = support::cap_request(52);
    let last = store
        .commit(&last_request)
        .expect("the final reserved slot is admitted");
    assert_eq!(last.sequence, head + 3);
    assert_eq!(root_tip(&root), MAX_RECORDS);
    let full = fs::read(root.join("root.state")).expect("full root state bytes");
    let single =
        fs::metadata(support::delta_path(&root, MAX_RECORDS)).expect("single-record metadata");
    assert_ne!(
        (single.dev(), single.ino()),
        (device, inode),
        "the single decision must not share the bundle inode"
    );

    assert_eq!(
        store
            .commit_bundled_pair(&first, &second)
            .expect("bundled replay at the cap"),
        bundled,
        "an exact bundle replay is decided before the capacity check"
    );
    assert_eq!(
        store.commit(&first).expect("first individual replay"),
        bundled[0]
    );
    assert_eq!(
        store.commit(&second).expect("second individual replay"),
        bundled[1]
    );
    assert_eq!(
        store
            .commit(&last_request)
            .expect("single replay at the cap"),
        last
    );
    assert_eq!(store.info().expect("cap info").head, head + 3);
    assert_eq!(root_tip(&root), MAX_RECORDS);
    assert_eq!(
        fs::read(root.join("root.state")).expect("root state bytes"),
        full,
        "replays must not republish the root"
    );
    assert!(matches!(
        store.commit(&support::cap_request(53)),
        Err(Error::Limit(_))
    ));

    let recovered = state::capture(&store, &root);
    drop(store);

    let mut store =
        CheckpointStore::open(&root, support::options()).expect("reopen the mixed chain");
    let work = store.recovery_work();
    assert_eq!(work.checkpoint_generation, 1);
    assert_eq!(
        work.replayed_records, 3,
        "two bundled members and one single record replay above the checkpoint"
    );
    assert_eq!(state::capture(&store, &root), recovered);
    assert_eq!(state::capture_cut(&store, head), before.head);
    assert_eq!(
        store
            .commit_bundled_pair(&first, &second)
            .expect("bundled replay after reopen"),
        bundled
    );
    drop(store);

    let newest = support::checkpoint_path(&root, 1);
    fs::remove_file(&newest).expect("remove the newest checkpoint");
    let mut store =
        CheckpointStore::open(&root, support::options()).expect("open from the older anchor");
    let fallback = store.recovery_work();
    assert_eq!(fallback.checkpoint_generation, 0);
    assert_eq!(
        fallback.replayed_records, MAX_RECORDS,
        "the older generation replays the exact single-plus-bundle prefix"
    );
    assert_eq!(state::capture(&store, &root), recovered);
    assert_eq!(state::capture_cut(&store, head), before.head);
    assert_eq!(
        store
            .commit_bundled_pair(&first, &second)
            .expect("bundled replay after fallback"),
        bundled
    );
    assert_eq!(
        store
            .commit(&last_request)
            .expect("single replay after fallback"),
        last
    );
    println!(
        "journal bundle evidence: logical_decisions=3 physical_files=2 aliases=2 header_bytes={} dev={device} inode={inode} cap={MAX_RECORDS} replayed=3 fallback_replayed={} receipts_stable=true",
        super::super::disk::BUNDLE_HEADER_BYTES,
        fallback.replayed_records
    );
}

#[test]
fn bundle_missing_second_member_refuses() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let prepared = support::seed_tail(&root, support::SEED_COUNT);
    let tip = root_tip(&root);
    let mut store = prepared.store;
    store
        .commit_bundled_pair(&support::cap_request(50), &support::cap_request(51))
        .expect("publish the bundled pair");
    drop(store);

    let first_path = support::delta_path(&root, tip + 1);
    let second_path = support::delta_path(&root, tip + 2);
    assert!(first_path.is_file() && second_path.is_file());
    fs::remove_file(support::checkpoint_path(&root, 1)).expect("remove the newest checkpoint");
    fs::remove_file(&second_path).expect("remove the second bundle member");
    assert!(
        first_path.is_file(),
        "the first alias must outlive removal of the second name"
    );
    assert!(!second_path.exists());

    let error = match CheckpointStore::open(&root, support::options()) {
        Ok(_) => panic!("a missing required bundle member must refuse readiness"),
        Err(error) => error,
    };
    assert!(
        matches!(error, Error::Corrupt("required catalog delta is missing")),
        "missing second member refusal: {error:?}"
    );
    assert!(first_path.is_file());
    println!(
        "journal bundle control evidence: control=missing_second_member newest=missing first_present=true second_present=false refused=true error={error:?}"
    );
}

#[test]
fn bundle_corrupt_second_member_refuses() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let prepared = support::seed_tail(&root, support::SEED_COUNT);
    let tip = root_tip(&root);
    let mut store = prepared.store;
    store
        .commit_bundled_pair(&support::cap_request(50), &support::cap_request(51))
        .expect("publish the bundled pair");
    drop(store);

    let first_path = support::delta_path(&root, tip + 1);
    let second_path = support::delta_path(&root, tip + 2);
    assert_same_inode(&first_path, &second_path);
    fs::remove_file(support::checkpoint_path(&root, 1)).expect("remove the newest checkpoint");
    let mut bytes = fs::read(&second_path).expect("read the bundled bytes");
    assert!(bytes.len() > 1);
    let last = bytes.len() - 1;
    bytes[last] ^= 0xff;
    fs::write(&second_path, &bytes).expect("flip the second member tail byte");
    assert_eq!(
        fs::read(&first_path).expect("first alias bytes"),
        bytes,
        "the surviving alias must expose the same damaged member"
    );
    assert!(first_path.is_file() && second_path.is_file());

    let error = match CheckpointStore::open(&root, support::options()) {
        Ok(_) => panic!("a corrupt second bundle member must refuse readiness"),
        Err(error) => error,
    };
    assert!(
        matches!(error, Error::Corrupt(_)),
        "corrupt second member refusal: {error:?}"
    );
    println!(
        "journal bundle control evidence: control=corrupt_second_member newest=missing aliases=2 flipped_last=true refused=true error={error:?}"
    );
}

#[test]
fn bundle_crash_during_journal() {
    crash::case(
        CheckpointCrash::DuringJournalBundle,
        "two_unit::checkpoint::tests::bundle::bundle_crash_during_journal",
    );
}

#[test]
fn bundle_crash_before_root() {
    crash::case(
        CheckpointCrash::BeforeTip,
        "two_unit::checkpoint::tests::bundle::bundle_crash_before_root",
    );
}

#[test]
fn bundle_crash_after_root() {
    crash::case(
        CheckpointCrash::AfterTip,
        "two_unit::checkpoint::tests::bundle::bundle_crash_after_root",
    );
}
