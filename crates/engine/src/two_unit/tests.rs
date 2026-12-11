use super::{CATALOG_FILE, CrashPoint, Unit, create, open, relocate};
use crate::{Error, RecoveryMode, Selector, VersionId};

mod support;

#[test]
fn crash_after_first_fragment() {
    if let Some((root, mode)) = support::child_context() {
        support::run_child(CrashPoint::AfterFirstFragment, mode, &root);
    }
    support::crash_case(
        CrashPoint::AfterFirstFragment,
        "two_unit::tests::crash_after_first_fragment",
    );
}

#[test]
fn crash_before_publish() {
    if let Some((root, mode)) = support::child_context() {
        support::run_child(CrashPoint::BeforePublish, mode, &root);
    }
    support::crash_case(
        CrashPoint::BeforePublish,
        "two_unit::tests::crash_before_publish",
    );
}

#[test]
fn crash_after_publish() {
    if let Some((root, mode)) = support::child_context() {
        support::run_child(CrashPoint::AfterPublish, mode, &root);
    }
    support::crash_case(
        CrashPoint::AfterPublish,
        "two_unit::tests::crash_after_publish",
    );
}

#[test]
fn pinned_temporal_and_paged_reads_survive_relocation() {
    for mode in support::MODES {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path().join("store");
        let mut store = create(&root, support::options(), mode).expect("create segmented store");
        store
            .commit(&support::prior_request())
            .expect("prior transaction");
        let old = store.pin(None).expect("pin prior cut");
        store
            .commit(&support::tombstone_request())
            .expect("tombstone transaction");
        let new = store.pin(None).expect("pin tombstone cut");
        assert_eq!(new.sequence, old.sequence + 1);

        let reference = support::reference_store(
            &root,
            mode,
            &[support::prior_request(), support::tombstone_request()],
        );

        assert_eq!(
            support::payload_of(&support::visible(&store, old, "alpha", Selector::Latest)),
            "alpha-v1"
        );
        assert_eq!(
            support::payload_of(&support::visible(&store, old, "bravo", Selector::Latest)),
            "bravo-v1"
        );
        assert_eq!(
            support::visible(&store, old, "alpha", Selector::EventTime(100)).id,
            VersionId {
                transaction: 1,
                ordinal: 0
            }
        );
        assert_eq!(
            support::visible(&store, old, "bravo", Selector::EventTime(200)).id,
            VersionId {
                transaction: 1,
                ordinal: 1
            }
        );
        assert_eq!(
            support::payload_of(&support::visible(&store, new, "alpha", Selector::Latest)),
            "alpha-v2"
        );
        let (marker, content) = store
            .deleted_content(new, "bravo")
            .expect("tombstone read")
            .expect("bravo is tombstoned");
        assert!(marker.operation.is_deleted());
        assert_eq!(
            marker.prior_live,
            Some(VersionId {
                transaction: 1,
                ordinal: 1
            })
        );
        assert_eq!(
            support::payload_of(content.as_ref().expect("prior live content")),
            "bravo-v1"
        );
        support::assert_same_reads(&store, &reference, new.sequence);

        let first_feed = store
            .feed(new, 0, support::single_row_page())
            .expect("first feed page");
        assert_eq!(first_feed.items.len(), 1);
        assert_eq!(first_feed.items[0].sequence, 1);
        let continuation = first_feed.next.expect("feed has a continuation");

        assert!(
            relocate(&mut store, 1, Unit::Even).expect("relocate Even fragment"),
            "the Even fragment must move"
        );
        assert!(
            !relocate(&mut store, 1, Unit::Even).expect("relocate twice"),
            "relocation is one-way"
        );

        assert_eq!(
            support::payload_of(&support::visible(&store, old, "bravo", Selector::Latest)),
            "bravo-v1"
        );
        assert_eq!(
            support::payload_of(&support::visible(
                &store,
                old,
                "bravo",
                Selector::EventTime(200)
            )),
            "bravo-v1"
        );
        let (_, content) = store
            .deleted_content(new, "bravo")
            .expect("tombstone read")
            .expect("bravo is tombstoned");
        assert_eq!(
            support::payload_of(content.as_ref().expect("prior live content")),
            "bravo-v1"
        );
        support::assert_same_reads(&store, &reference, new.sequence);

        drop(store);
        let mut store = open(&root, support::options()).expect("reopen segmented store");
        assert!(
            !relocate(&mut store, 1, Unit::Even).expect("relocate after reopen"),
            "relocation stays done across reopen"
        );
        support::assert_same_reads(&store, &reference, new.sequence);

        assert_eq!(
            support::payload_of(&support::visible(&store, old, "alpha", Selector::Latest)),
            "alpha-v1"
        );
        assert_eq!(
            support::payload_of(&support::visible(&store, old, "bravo", Selector::Latest)),
            "bravo-v1"
        );
        assert_eq!(
            support::payload_of(&support::visible(
                &store,
                old,
                "alpha",
                Selector::EventTime(100)
            )),
            "alpha-v1"
        );
        assert_eq!(
            support::payload_of(&support::visible(&store, new, "alpha", Selector::Latest)),
            "alpha-v2"
        );
        let (marker, content) = store
            .deleted_content(new, "bravo")
            .expect("tombstone read")
            .expect("bravo is tombstoned");
        assert!(marker.operation.is_deleted());
        assert_eq!(
            support::payload_of(content.as_ref().expect("prior live content")),
            "bravo-v1"
        );

        let replay = store
            .feed(new, 0, support::single_row_page())
            .expect("feed replay after relocation");
        assert_eq!(replay.items.len(), 1);
        assert_eq!(replay.items[0].sequence, 1);
        let second = store
            .feed(new, continuation, support::single_row_page())
            .expect("feed continuation after relocation");
        assert_eq!(second.items.len(), 1);
        assert_eq!(second.items[0].sequence, 2);

        println!(
            "two-unit relocation evidence: mode={mode:?} old_cut={} new_cut={} feed_continuation={} relocated_unit=even",
            old.sequence, new.sequence, continuation
        );
    }
}

#[test]
fn removing_former_placement_after_relocation_proves_locator_switch() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let mut store =
        create(&root, support::options(), RecoveryMode::Scan).expect("create segmented store");
    store
        .commit(&support::prior_request())
        .expect("prior transaction");
    drop(store);

    let former = support::extent(&root, Unit::Even, 1, false);
    assert!(
        former.is_file(),
        "the Even fragment of the prior transaction must exist"
    );
    let mut store = open(&root, support::options()).expect("open segmented store");
    assert!(relocate(&mut store, 1, Unit::Even).expect("relocate Even fragment"));
    let switched = support::extent(&root, Unit::Even, 1, true);
    assert_ne!(former, switched, "relocation must use a new placement");
    assert!(switched.is_file(), "the new placement must be populated");
    let cut = store.pin(None).expect("pin");
    assert_eq!(
        support::payload_of(&support::visible(&store, cut, "bravo", Selector::Latest)),
        "bravo-v1"
    );
    drop(store);

    std::fs::remove_file(&former).expect("remove only the former placement");
    assert!(!former.exists());

    let mut store = open(&root, support::options()).expect("reopen after removing former copy");
    let cut = store.pin(None).expect("pin");
    assert_eq!(
        support::payload_of(&support::visible(&store, cut, "bravo", Selector::Latest)),
        "bravo-v1"
    );
    assert_eq!(
        support::payload_of(&support::visible(&store, cut, "alpha", Selector::Latest)),
        "alpha-v1"
    );
    assert!(
        !relocate(&mut store, 1, Unit::Even).expect("relocate after reopen"),
        "relocation stays done after reopen"
    );
    println!(
        "two-unit removal evidence: former={} switched={} reads_after_removal=alpha,bravo",
        former.display(),
        switched.display()
    );
}

#[test]
fn missing_published_fragment_fails_closed_and_poisons() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let mut store =
        create(&root, support::options(), RecoveryMode::Scan).expect("create segmented store");
    store
        .commit(&support::prior_request())
        .expect("prior transaction");
    drop(store);

    let target = support::extent(&root, Unit::Even, 1, false);
    std::fs::remove_file(&target).expect("remove a published fragment");
    let store =
        open(&root, support::options()).expect("a clean open must not read the payload fragments");
    let cut = store.pin(None).expect("pin");
    let error = store
        .point(cut, "bravo", Selector::Latest)
        .expect_err("a missing referenced fragment must fail closed");
    assert!(
        matches!(error, Error::Corrupt(_) | Error::Storage(_) | Error::Io(_)),
        "unexpected error: {error:?}"
    );
    assert!(
        matches!(store.info(), Err(Error::NeedsRecovery)),
        "the handle must be poisoned after {error:?}"
    );
    assert!(matches!(
        store.point(cut, "alpha", Selector::Latest),
        Err(Error::NeedsRecovery)
    ));
    println!("two-unit missing evidence: error={error:?} poisoned=true");
}

#[test]
fn same_length_damaged_fragment_fails_closed_and_poisons() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let mut store =
        create(&root, support::options(), RecoveryMode::Scan).expect("create segmented store");
    store
        .commit(&support::prior_request())
        .expect("prior transaction");
    drop(store);

    let target = support::extent(&root, Unit::Even, 1, false);
    let mut bytes = std::fs::read(&target).expect("read a published fragment");
    assert!(bytes.len() > 4, "published fragment is too small to damage");
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0x01;
    let damaged_len = bytes.len();
    std::fs::write(&target, &bytes).expect("write the damaged fragment");
    assert_eq!(
        std::fs::metadata(&target).expect("metadata").len() as usize,
        damaged_len,
        "damage must preserve the fragment length"
    );

    let store =
        open(&root, support::options()).expect("a clean open must not read the payload fragments");
    let cut = store.pin(None).expect("pin");
    let error = store
        .point(cut, "bravo", Selector::Latest)
        .expect_err("same-length damage must fail closed");
    assert!(
        matches!(error, Error::Corrupt(_) | Error::Storage(_)),
        "unexpected error: {error:?}"
    );
    assert!(
        matches!(store.info(), Err(Error::NeedsRecovery)),
        "the handle must be poisoned after {error:?}"
    );
    println!("two-unit damage evidence: error={error:?} poisoned=true bytes={damaged_len}");
}

#[test]
fn legacy_store_open_refuses_segmented_layout() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let mut store =
        create(&root, support::options(), RecoveryMode::Scan).expect("create segmented store");
    store
        .commit(&support::prior_request())
        .expect("prior transaction");
    drop(store);

    assert!(root.join(CATALOG_FILE).is_file(), "catalog must exist");
    assert!(
        !root.join(crate::STORE_FILE).exists(),
        "the segmented layout must not write a legacy authority"
    );
    assert!(
        crate::Store::open(&root, support::options()).is_err(),
        "legacy Store::open must refuse a segmented root"
    );
    println!("two-unit legacy evidence: root_refused=true catalog=two-unit.qdb");
}

#[test]
fn legacy_store_open_refuses_copied_catalog_at_legacy_name() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let mut store =
        create(&root, support::options(), RecoveryMode::Scan).expect("create segmented store");
    store
        .commit(&support::prior_request())
        .expect("prior transaction");
    drop(store);

    let legacy = tmp.path().join("legacy");
    std::fs::create_dir(&legacy).expect("create legacy root");
    std::fs::copy(root.join(CATALOG_FILE), legacy.join(crate::STORE_FILE))
        .expect("copy the catalog under the legacy name");
    assert!(
        matches!(
            crate::Store::open(&legacy, support::options()),
            Err(Error::Unsupported(_))
        ),
        "legacy Store::open must refuse a copied segmented catalog"
    );
    println!("two-unit legacy evidence: copied_catalog_refused=true");
}

#[test]
fn cold_fan_out_bounds_payload_opens() {
    for mode in support::MODES {
        for count in [2usize, 32, 128] {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root = tmp.path().join("store");
            let mut store =
                create(&root, support::options(), mode).expect("create segmented store");
            for index in 0..count {
                store
                    .commit(&support::cold_request(index))
                    .expect("cold transaction");
            }
            store
                .commit(&support::tail_request())
                .expect("active tail transaction");
            let tail_sequence = count as u64 + 1;
            for sequence in 1..=tail_sequence {
                assert_eq!(
                    support::present_units(&root, sequence),
                    2,
                    "transaction {sequence} must hold one fragment per unit"
                );
            }
            drop(store);

            let store = open(&root, support::options()).expect("clean reopen");
            let clean = crate::two_unit::payload_work(&store).expect("clean payload work");
            assert_eq!(
                clean.fragment_opens, 0,
                "a clean reopen must not open payload fragments"
            );
            assert_eq!(
                clean.stored_bytes_read, 0,
                "a clean reopen must not read payload bytes"
            );

            let cut = store.pin(None).expect("pin");
            assert_eq!(cut.sequence, tail_sequence);
            let alpha = support::visible(&store, cut, "alpha", Selector::Latest);
            assert_eq!(
                alpha.id,
                VersionId {
                    transaction: tail_sequence,
                    ordinal: 0
                }
            );
            assert_eq!(support::payload_of(&alpha), "tail-alpha");

            let work = crate::two_unit::payload_work(&store).expect("lookup payload work");
            assert!(
                (1..=2).contains(&work.fragment_opens),
                "one lookup needs 1 or 2 fragment opens, got {} with {count} cold transactions",
                work.fragment_opens
            );
            let tail_bytes = support::extent_len(&root, Unit::Even, tail_sequence, false)
                + support::extent_len(&root, Unit::Odd, tail_sequence, false);
            let cold_bytes: u64 = (1..=count as u64)
                .map(|sequence| {
                    support::extent_len(&root, Unit::Even, sequence, false)
                        + support::extent_len(&root, Unit::Odd, sequence, false)
                })
                .sum();
            assert!(
                work.stored_bytes_read > 0,
                "the lookup read no payload bytes"
            );
            assert!(
                work.stored_bytes_read <= tail_bytes,
                "read {} bytes but the selected transaction holds {tail_bytes}",
                work.stored_bytes_read
            );
            assert!(
                work.stored_bytes_read < cold_bytes,
                "read {} of {cold_bytes} payload bytes with {count} cold transactions",
                work.stored_bytes_read
            );

            println!(
                "two-unit fan-out evidence: mode={mode:?} cold_transactions={count} cold_fragments={} tail_sequence={tail_sequence} lookup=alpha fragment_opens={} stored_bytes_read={} tail_bytes={tail_bytes} cold_bytes={cold_bytes}",
                count * 2,
                work.fragment_opens,
                work.stored_bytes_read
            );
        }
    }
}
