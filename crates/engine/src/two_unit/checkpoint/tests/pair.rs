use std::fs;
use std::path::{Path, PathBuf};

use super::super::{CheckpointStore, MAX_RECORDS};
use super::{state, support};
use crate::{CommitRequest, Error, Mutation, Operation, Selector};

mod crash;

fn put_request(entity: &str, id: &str, payload: &str) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations: vec![Mutation {
            entity: entity.into(),
            event_time: None,
            operation: Operation::Put {
                payload: payload.into(),
            },
        }],
    }
}

fn restore_request(entity: &str, id: &str) -> CommitRequest {
    CommitRequest {
        request_id: id.into(),
        mutations: vec![Mutation {
            entity: entity.into(),
            event_time: None,
            operation: Operation::Restore {
                payload: "restored".into(),
            },
        }],
    }
}

/// Same request ID with a different payload binds a different intent.
fn conflicting(request: &CommitRequest) -> CommitRequest {
    let mut mutations = request.mutations.clone();
    for mutation in &mut mutations {
        if let Operation::Put { payload } = &mut mutation.operation {
            payload.push_str("-conflict");
        }
    }
    CommitRequest {
        request_id: request.request_id.clone(),
        mutations,
    }
}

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

fn state_anchor(root: &Path) -> [u8; 32] {
    let value = root_state(root);
    let bytes = value["anchor"].as_array().expect("root anchor");
    let mut anchor = [0; 32];
    for (slot, byte) in anchor.iter_mut().zip(bytes) {
        *slot = u8::try_from(byte.as_u64().expect("anchor byte")).expect("anchor fits u8");
    }
    anchor
}

fn delta_previous(bytes: &[u8]) -> [u8; 32] {
    bytes[12..44].try_into().expect("delta previous anchor")
}

fn delta_anchor(bytes: &[u8]) -> [u8; 32] {
    bytes[bytes.len() - 32..].try_into().expect("delta anchor")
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

#[test]
fn pair_publishes_two_decisions_once() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let prepared = support::seed_tail(&root, support::SEED_COUNT);
    let support::SeededTail {
        mut store, head, ..
    } = prepared;
    assert_eq!(head, support::SEED_COUNT + support::TAIL_COMMITS);
    let old_tip = root_tip(&root);
    assert_eq!(old_tip, support::TAIL_DECISIONS);
    let old_anchor = state_anchor(&root);
    let before = state::capture(&store, &root);

    let first = support::cap_request(50);
    let second = support::cap_request(51);
    crate::ack_trace::begin();
    let paired = store
        .commit_pair(&first, &second)
        .expect("pair publishes both decisions");
    let phases = crate::ack_trace::finish();

    assert_eq!(phases.root.calls, 1, "one root publication per pair");
    assert_eq!(phases.journal.calls, 2, "two individually synced deltas");
    assert_eq!(paired[0].sequence, head + 1);
    assert_eq!(paired[1].sequence, head + 2);
    assert_eq!(paired[0].events, 1);
    assert_eq!(paired[1].events, 1);
    assert_eq!(store.info().expect("pair info").head, head + 2);
    assert_eq!(root_head(&root), head + 2);
    assert_eq!(root_tip(&root), old_tip + 2);

    let first_delta = fs::read(support::delta_path(&root, old_tip + 1)).expect("first delta");
    let second_delta = fs::read(support::delta_path(&root, old_tip + 2)).expect("second delta");
    assert_eq!(
        delta_previous(&first_delta),
        old_anchor,
        "delta chain start"
    );
    assert_eq!(
        delta_previous(&second_delta),
        delta_anchor(&first_delta),
        "the second delta continues the first"
    );
    assert_eq!(
        delta_anchor(&second_delta),
        state_anchor(&root),
        "one durable root ends the two-delta chain"
    );

    let older = store.pin(Some(head)).expect("pin the pre-pair cut");
    for entity in ["cap-key-50", "cap-key-51"] {
        assert!(
            store
                .point(older, entity, Selector::Latest)
                .expect("pre-pair point")
                .is_none(),
            "{entity} must stay invisible before the shared root"
        );
    }
    let newest = store.pin(None).expect("pin the paired cut");
    assert_eq!(
        support::payload(&support::visible(
            &store,
            newest,
            "cap-key-50",
            Selector::Latest
        )),
        "v50"
    );
    assert_eq!(
        support::payload(&support::visible(
            &store,
            newest,
            "cap-key-51",
            Selector::Latest
        )),
        "v51"
    );
    let feed = state::feed_rows(&store, newest);
    assert_eq!(feed.len() as u64, head + 2);
    assert_eq!(feed[feed.len() - 2].0, head + 1);
    assert_eq!(feed[feed.len() - 2].1, "cap-50");
    assert_eq!(feed[feed.len() - 1].0, head + 2);
    assert_eq!(feed[feed.len() - 1].1, "cap-51");

    assert_eq!(store.commit(&first).expect("first retry"), paired[0]);
    assert_eq!(store.commit(&second).expect("second retry"), paired[1]);
    assert_eq!(
        store.commit_pair(&first, &second).expect("paired retry"),
        paired
    );
    assert_eq!(store.info().expect("stable info").head, head + 2);
    let recovered = state::capture(&store, &root);
    drop(store);

    let mut store = CheckpointStore::open(&root, support::options()).expect("reopen the pair");
    assert_eq!(
        store.recovery_work().replayed_records,
        2,
        "the two journal deltas above the newest checkpoint replay"
    );
    assert_eq!(state::capture(&store, &root), recovered);
    assert_eq!(state::capture_cut(&store, head), before.head);
    assert_eq!(
        store.commit_pair(&first, &second).expect("paired replay"),
        paired
    );
    println!(
        "group pair evidence: root_publications={} journal_deltas={} head_delta=2 replayed_records=2 ordering=stable",
        phases.root.calls, phases.journal.calls
    );
}

#[test]
fn pair_reserves_two_slots_and_replays_at_the_cap() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let prepared = support::seed_tail(&root, support::SEED_COUNT);
    let support::SeededTail {
        mut store, head, ..
    } = prepared;

    let first = support::cap_request(50);
    let second = support::cap_request(51);
    let paired = store
        .commit_pair(&first, &second)
        .expect("a pair is admitted while two slots remain");
    assert_eq!(paired[0].sequence, head + 1);
    assert_eq!(paired[1].sequence, head + 2);
    let tip = root_tip(&root);
    assert_eq!(tip, support::TAIL_DECISIONS + 2);

    // Only one slot is left: a new pair must be refused before any write.
    let before = tree(&root);
    let root_before = fs::read(root.join("root.state")).expect("root state bytes");
    let error = store
        .commit_pair(&support::cap_request(52), &support::cap_request(53))
        .expect_err("two reserved slots exceed the older-anchor cap");
    assert!(matches!(error, Error::Limit(_)), "cap refusal: {error:?}");
    assert_eq!(
        root_tip(&root),
        tip,
        "a refused pair must not advance the root"
    );
    assert_eq!(
        fs::read(root.join("root.state")).expect("root state bytes"),
        root_before
    );
    assert_eq!(
        tree(&root),
        before,
        "a refused pair must not write a delta or a payload fragment"
    );
    assert!(!support::delta_path(&root, tip + 1).exists());
    assert!(!support::delta_path(&root, tip + 2).exists());

    // The last slot is admitted, filling the older-anchor cap.
    let last = store
        .commit(&support::cap_request(52))
        .expect("the final reserved slot is admitted");
    assert_eq!(last.sequence, head + 3);
    assert_eq!(root_tip(&root), MAX_RECORDS);
    let full = fs::read(root.join("root.state")).expect("full root state bytes");

    assert_eq!(
        store
            .commit_pair(&first, &second)
            .expect("paired replay at the cap"),
        paired,
        "an exact pair replay is decided before the capacity check"
    );
    assert_eq!(
        store.commit(&first).expect("individual replay at the cap"),
        paired[0]
    );
    assert_eq!(
        store.commit(&second).expect("individual replay at the cap"),
        paired[1]
    );
    assert_eq!(store.info().expect("full info").head, head + 3);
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
    println!(
        "group cap evidence: older_generation=0 used={MAX_RECORDS} cap={MAX_RECORDS} refused_pair=true write_on_refusal=0 pair_replay=true"
    );
}

#[test]
fn pair_rejects_mixed_duplicate_and_conflict_before_write() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let mut store = support::seed(&root, support::SEED_COUNT);
    let head = store.info().expect("seeded info").head;
    assert_eq!(head, support::SEED_COUNT);

    let first = support::cap_request(50);
    let second = support::cap_request(51);
    let paired = store
        .commit_pair(&first, &second)
        .expect("both distinct new IDs are admitted");
    assert_eq!(paired[0].sequence, head + 1);
    assert_eq!(paired[1].sequence, head + 2);
    assert_eq!(root_tip(&root), 2);

    let before = tree(&root);
    let root_before = fs::read(root.join("root.state")).expect("root state bytes");

    let conflict_first = conflicting(&first);
    assert!(matches!(
        store.commit_pair(&conflict_first, &second),
        Err(Error::RequestConflict)
    ));
    let conflict_second = conflicting(&second);
    assert!(matches!(
        store.commit_pair(&first, &conflict_second),
        Err(Error::RequestConflict)
    ));

    let mixed = store.commit_pair(&first, &support::cap_request(52));
    assert!(matches!(mixed, Err(Error::Invalid(_))), "{mixed:?}");
    let mixed_reversed = store.commit_pair(&support::cap_request(52), &first);
    assert!(matches!(mixed_reversed, Err(Error::Invalid(_))));
    let duplicate = store.commit_pair(&support::cap_request(52), &support::cap_request(52));
    assert!(matches!(duplicate, Err(Error::Invalid(_))));
    let duplicate_existing = store.commit_pair(&first, &first);
    assert!(matches!(duplicate_existing, Err(Error::Invalid(_))));

    assert_eq!(
        tree(&root),
        before,
        "rejected pairs must not stage a delta or payload"
    );
    assert_eq!(
        fs::read(root.join("root.state")).expect("root state bytes"),
        root_before,
        "rejected pairs must not publish a root"
    );
    assert_eq!(root_tip(&root), 2);
    assert_eq!(store.info().expect("stable info").head, head + 2);
    assert_eq!(
        store
            .commit_pair(&first, &second)
            .expect("exact pair replay"),
        paired
    );
    println!(
        "group pair evidence: mixed=invalid duplicate=invalid conflicting=conflict writes_on_reject=0 head={}",
        store.info().expect("final info").head
    );
}

#[test]
fn pair_second_apply_failure_discards_the_private_view() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let prepared = support::seed_tail(&root, support::SEED_COUNT);
    let support::SeededTail {
        mut store, head, ..
    } = prepared;
    let baseline = state::capture(&store, &root);
    let old_cut = state::capture_cut(&store, head);
    let root_before = fs::read(root.join("root.state")).expect("root state bytes");
    let tip_before = root_tip(&root);
    assert_eq!(tip_before, support::TAIL_DECISIONS);

    let first = put_request("pair-fail-key", "pair-fail-first", "live");
    // The first decision makes the key live, so restoring it must fail when
    // the second decision is applied to the same private view.
    let second = restore_request("pair-fail-key", "pair-fail-second");
    let error = store
        .commit_pair(&first, &second)
        .expect_err("restoring a key written by the first decision must fail");
    assert!(matches!(error, Error::Invalid(_)), "{error:?}");
    assert!(matches!(store.info(), Err(Error::NeedsRecovery)));
    assert!(matches!(
        store.commit(&support::cap_request(60)),
        Err(Error::NeedsRecovery)
    ));
    assert!(matches!(store.pin(None), Err(Error::NeedsRecovery)));
    assert!(matches!(
        store.commit_pair(&first, &second),
        Err(Error::NeedsRecovery)
    ));

    assert_eq!(
        fs::read(root.join("root.state")).expect("root state bytes"),
        root_before,
        "a failed second decision must leave the old tip"
    );
    assert_eq!(root_tip(&root), tip_before);
    assert_eq!(root_head(&root), head);
    assert!(
        support::delta_path(&root, tip_before + 1).is_file(),
        "the first decision's durable delta remains staged"
    );
    assert!(
        !support::delta_path(&root, tip_before + 2).exists(),
        "the failed second decision writes no delta"
    );

    drop(store);
    let mut store = CheckpointStore::open(&root, support::options()).expect("reopen after failure");
    assert_eq!(store.info().expect("recovered info").head, head);
    assert_eq!(store.recovery_work().replayed_records, 0);
    assert_eq!(state::capture(&store, &root), baseline);
    assert_eq!(state::capture_cut(&store, head), old_cut);
    let cut = store.pin(None).expect("pin recovered head");
    assert!(
        store
            .point(cut, "pair-fail-key", Selector::Latest)
            .expect("recovered point")
            .is_none(),
        "the staged pair must not become visible"
    );

    let first_receipt = store
        .commit(&first)
        .expect("the first decision retries alone");
    assert_eq!(first_receipt.sequence, head + 1);
    assert!(matches!(store.commit(&second), Err(Error::Invalid(_))));
    drop(store);

    let newest = support::checkpoint_path(&root, 1);
    fs::remove_file(&newest).expect("remove the newest checkpoint");
    let mut store =
        CheckpointStore::open(&root, support::options()).expect("open from the older anchor");
    let work = store.recovery_work();
    assert_eq!(work.checkpoint_generation, 0);
    assert_eq!(work.replayed_records, support::TAIL_DECISIONS + 1);
    assert_eq!(store.info().expect("older-anchor info").head, head + 1);
    assert_eq!(
        store.commit(&first).expect("replay after fallback"),
        first_receipt
    );
    assert_eq!(state::capture_cut(&store, head), old_cut);
    println!(
        "group pair evidence: second_apply=failed tip_published=false view=NeedsRecovery fallback_generation={} fallback_replayed={} first_sequence={}",
        work.checkpoint_generation, work.replayed_records, first_receipt.sequence
    );
}

#[test]
fn pair_crash_after_first_delta() {
    crash::case(
        super::super::CheckpointCrash::AfterFirstGroupDelta,
        "two_unit::checkpoint::tests::pair::pair_crash_after_first_delta",
    );
}

#[test]
fn pair_crash_before_root() {
    crash::case(
        super::super::CheckpointCrash::BeforeTip,
        "two_unit::checkpoint::tests::pair::pair_crash_before_root",
    );
}

#[test]
fn pair_crash_after_root() {
    crash::case(
        super::super::CheckpointCrash::AfterTip,
        "two_unit::checkpoint::tests::pair::pair_crash_after_root",
    );
}
