use std::sync::Arc;

use crate::two_unit::{CrashPoint, Extents, Unit, payload_work, relocate, seal};
use crate::{Error, PageLimits, RecoveryMode, Selector, VersionId};

mod crash;
mod fixture;
use fixture::*;

#[test]
fn seal_rejects_invalid_ranges_and_is_idempotent() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let baseline = seed(&root, RecoveryMode::Scan);
    let mut store = reopen(&root);

    assert!(
        matches!(
            seal(&mut store, FIRST, FIRST, Unit::Odd),
            Err(Error::Invalid(_))
        ),
        "a one-transaction pack must be refused"
    );
    assert!(
        matches!(
            seal(&mut store, LAST, FIRST, Unit::Odd),
            Err(Error::Invalid(_))
        ),
        "an inverted range must be refused"
    );
    assert!(
        matches!(
            seal(&mut store, FIRST, HEAD, Unit::Odd),
            Err(Error::Invalid(_))
        ),
        "a pack ending at the head must be refused"
    );

    assert!(
        seal(&mut store, FIRST, LAST, Unit::Odd).expect("seal Odd range"),
        "the first seal publishes"
    );
    assert!(
        matches!(
            seal(&mut store, LAST, HEAD - 1, Unit::Odd),
            Err(Error::Invalid(_))
        ),
        "a range overlapping a published pack must be refused"
    );
    assert!(
        !seal(&mut store, FIRST, LAST, Unit::Odd).expect("seal Odd range again"),
        "a repeated seal is idempotent"
    );
    assert!(
        seal(&mut store, FIRST, LAST, Unit::Even).expect("seal Even range"),
        "the other unit may own the same interval"
    );
    assert!(
        !seal(&mut store, FIRST, LAST, Unit::Even).expect("seal Even range again"),
        "the Even seal is idempotent"
    );
    assert_info(&store.info().expect("info"), &baseline.info);

    let cut = store.pin(None).expect("pin");
    for sequence in FIRST..=LAST {
        for unit in [Unit::Odd, Unit::Even] {
            let piece = piece_at(&store, cut, sequence, unit);
            assert!(piece.packed.is_some(), "unit {unit:?} must be packed");
            assert!(!piece.relocated);
        }
    }
    assert!(pack(&root, Unit::Odd, false).is_file());
    assert!(pack(&root, Unit::Even, false).is_file());
    println!(
        "packs seal validity evidence: short_range=refused beyond_head=refused overlap=refused idempotent=true per_unit=true head={}",
        store.info().expect("info").head
    );
}

#[test]
fn seal_crash_before_publish() {
    if let Some(context) = child_context() {
        run_child(context);
    }
    crash::seal_crash(
        CrashPoint::BeforePublish,
        "two_unit::packs::tests::seal_crash_before_publish",
    );
}

#[test]
fn seal_crash_after_publish() {
    if let Some(context) = child_context() {
        run_child(context);
    }
    crash::seal_crash(
        CrashPoint::AfterPublish,
        "two_unit::packs::tests::seal_crash_after_publish",
    );
}

#[test]
fn relocate_crash_before_publish() {
    if let Some(context) = child_context() {
        run_child(context);
    }
    crash::relocate_crash(
        CrashPoint::BeforePublish,
        "two_unit::packs::tests::relocate_crash_before_publish",
    );
}

#[test]
fn relocate_crash_after_publish() {
    if let Some(context) = child_context() {
        run_child(context);
    }
    crash::relocate_crash(
        CrashPoint::AfterPublish,
        "two_unit::packs::tests::relocate_crash_after_publish",
    );
}

#[test]
fn old_snapshot_survives_layout_changes_then_closed_handle_cleanup() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    let baseline = seed(&root, RecoveryMode::Scan);
    let mut store = reopen(&root);
    let cut = store.pin(None).expect("pin head");
    let before = crate::read::snapshot_at(&store.db, cut).expect("snapshot before seal");
    let extents: Arc<Extents> = Arc::clone(store.extents.as_ref().expect("two-unit extents"));
    assert!(piece_in(&before, FIRST, Unit::Odd).packed.is_none());
    let mut lease = store.audit_reader().expect("audit lease before seal");

    assert!(seal(&mut store, FIRST, LAST, Unit::Odd).expect("seal Odd range"));
    let after_seal = crate::read::snapshot_at(&store.db, cut).expect("snapshot after seal");
    assert!(piece_in(&after_seal, FIRST, Unit::Odd).packed.is_some());
    assert!(
        piece_in(&before, FIRST, Unit::Odd).packed.is_none(),
        "the old catalog snapshot must keep the loose locator"
    );
    for sequence in FIRST..=LAST {
        assert!(
            loose(&root, Unit::Odd, sequence).is_file(),
            "the loose copy is retained for old readers"
        );
        let raw = locator_at(&store, cut, sequence);
        assert!(piece_of(&raw, Unit::Even).packed.is_none());
    }
    assert_snapshot_feed_matches(&before, &extents, cut, &store);
    assert_eq!(
        lease
            .audit_page(cut, 0, PageLimits::default())
            .expect("snapshot audit after seal"),
        store
            .audit_page(cut, 0, PageLimits::default())
            .expect("current audit after seal")
    );

    assert!(relocate(&mut store, MOVED, Unit::Odd).expect("relocate packed range"));
    let after_move = crate::read::snapshot_at(&store.db, cut).expect("snapshot after move");
    for sequence in FIRST..=LAST {
        let odd = piece_in(&after_move, sequence, Unit::Odd);
        assert!(odd.packed.is_some() && odd.relocated);
    }
    let former = pack(&root, Unit::Odd, false);
    let moved = pack(&root, Unit::Odd, true);
    assert!(former.is_file(), "the former pack is retained");
    assert!(moved.is_file(), "the new pack is populated");
    assert_ne!(former, moved);
    assert_snapshot_feed_matches(&after_seal, &extents, cut, &store);
    assert_eq!(
        lease
            .audit_page(cut, 0, PageLimits::default())
            .expect("snapshot audit after move"),
        store
            .audit_page(cut, 0, PageLimits::default())
            .expect("current audit after move")
    );
    let pinned = store
        .point(
            cut,
            "alpha",
            Selector::Exact(VersionId {
                transaction: FIRST,
                ordinal: 0,
            }),
        )
        .expect("pinned point through the pack")
        .expect("alpha is published");
    assert_eq!(payload_of(&pinned), "alpha-01");
    for sequence in FIRST..=LAST {
        assert!(loose(&root, Unit::Odd, sequence).is_file());
    }
    assert!(former.is_file(), "no live reclamation of obsolete copies");

    drop(lease);
    drop(before);
    drop(after_seal);
    drop(after_move);
    drop(extents);
    drop(store);

    for sequence in FIRST..=LAST {
        std::fs::remove_file(loose(&root, Unit::Odd, sequence))
            .expect("remove obsolete loose copy");
    }
    std::fs::remove_file(&former).expect("remove obsolete pack placement");
    assert!(!former.exists());

    let mut store = reopen(&root);
    assert!(!former.exists());
    assert!(moved.is_file());
    for sequence in FIRST..=LAST {
        assert!(!loose(&root, Unit::Odd, sequence).exists());
        let alpha = store
            .point(
                store.pin(Some(sequence)).expect("pin cleaned cut"),
                "alpha",
                Selector::Exact(VersionId {
                    transaction: sequence,
                    ordinal: 0,
                }),
            )
            .expect("point from the relocated pack")
            .expect("alpha is published");
        assert_eq!(payload_of(&alpha), format!("alpha-{sequence:02}"));
    }
    assert!(
        !relocate(&mut store, MOVED, Unit::Odd).expect("relocate after cleanup"),
        "the relocation stays done after reopen"
    );
    let reference_store = reference(
        &tmp.path().join("reference"),
        RecoveryMode::Scan,
        &baseline.requests,
    );
    assert_reads(&store, &reference_store, HEAD);
    assert_audit(&store, &reference_store, HEAD);
    assert_info(&store.info().expect("info"), &baseline.info);
    println!(
        "packs snapshot evidence: seal_old_locator=loose seal_new_locator=pack relocate_old_pack=retained relocate_new_pack=readable obsolete_copies_removed=true live_reclamation=false head={}",
        store.info().expect("info").head
    );
}

#[test]
fn point_read_opens_only_the_selected_pack_slices() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    seed(&root, RecoveryMode::Scan);
    let mut store = reopen(&root);
    assert!(seal(&mut store, FIRST, LAST, Unit::Odd).expect("seal Odd range"));
    assert!(seal(&mut store, FIRST, LAST, Unit::Even).expect("seal Even range"));
    let cut = store.pin(None).expect("pin");

    let odd_first = piece_at(&store, cut, FIRST, Unit::Odd);
    let even_first = piece_at(&store, cut, FIRST, Unit::Even);
    let odd_second = piece_at(&store, cut, LAST, Unit::Odd);
    let even_second = piece_at(&store, cut, LAST, Unit::Even);
    let odd_pack = file_bytes(&pack(&root, Unit::Odd, false)).len() as u64;
    let even_pack = file_bytes(&pack(&root, Unit::Even, false)).len() as u64;
    let whole_packs = odd_pack + even_pack;
    let first_slice = odd_first.stored_bytes as u64 + even_first.stored_bytes as u64;
    let second_slice = odd_second.stored_bytes as u64 + even_second.stored_bytes as u64;
    assert!(first_slice < whole_packs);
    assert!(second_slice < whole_packs);
    drop(store);

    for unit in [Unit::Odd, Unit::Even] {
        for sequence in FIRST..=LAST {
            std::fs::remove_file(loose(&root, unit, sequence)).expect("remove the loose placement");
        }
    }

    let store = reopen(&root);
    let before = payload_work(&store).expect("payload work before");
    let first = store
        .point(
            store.pin(Some(FIRST)).expect("pin first cut"),
            "alpha",
            Selector::Latest,
        )
        .expect("first point")
        .expect("alpha is published");
    assert_eq!(payload_of(&first), "alpha-01");
    let after_first = payload_work(&store).expect("payload work after first");
    assert_eq!(
        after_first.fragment_opens - before.fragment_opens,
        2,
        "one slice per unit for the selected transaction"
    );
    assert_eq!(
        after_first.stored_bytes_read - before.stored_bytes_read,
        first_slice,
        "the read must be exactly the selected transaction's slices"
    );

    let second = store
        .point(
            store.pin(Some(LAST)).expect("pin second cut"),
            "alpha",
            Selector::Latest,
        )
        .expect("second point")
        .expect("alpha is published");
    assert_eq!(payload_of(&second), "alpha-02");
    let after_second = payload_work(&store).expect("payload work after second");
    assert_eq!(
        after_second.fragment_opens - after_first.fragment_opens,
        2,
        "one slice per unit for the second transaction"
    );
    assert_eq!(
        after_second.stored_bytes_read - after_first.stored_bytes_read,
        second_slice,
        "the second read must be exactly its slices"
    );
    println!(
        "packs slice evidence: pack_files=2 whole_packs={whole_packs} selected_first={first_slice} selected_second={second_slice} fragment_opens=2 loose_copies_absent=true"
    );
}

#[test]
fn damaged_pack_slice_fails_closed_while_loose_copy_remains() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("store");
    seed(&root, RecoveryMode::Scan);
    let mut store = reopen(&root);
    assert!(seal(&mut store, FIRST, LAST, Unit::Odd).expect("seal Odd range"));
    let cut = store.pin(None).expect("pin");
    let intact = piece_at(&store, cut, FIRST, Unit::Odd);
    let damaged = piece_at(&store, cut, LAST, Unit::Odd);
    assert!(intact.packed.is_some() && damaged.packed.is_some());
    drop(store);

    let path = pack(&root, Unit::Odd, false);
    let mut bytes = std::fs::read(&path).expect("read sealed pack");
    let position = damaged.packed.as_ref().expect("Odd piece is packed");
    assert!(
        position.offset + damaged.stored_bytes <= bytes.len(),
        "packed position must cover the selected slice"
    );
    let damaged_len = bytes.len();
    bytes[position.offset + damaged.stored_bytes / 2] ^= 0x01;
    std::fs::write(&path, &bytes).expect("write damaged pack");
    assert_eq!(
        std::fs::metadata(&path).expect("metadata").len() as usize,
        damaged_len,
        "damage must preserve the pack length"
    );
    assert!(
        loose(&root, Unit::Odd, LAST).is_file(),
        "the old loose copy is still retained"
    );

    let store = reopen(&root);
    let selected = store
        .point(
            store.pin(Some(FIRST)).expect("pin intact cut"),
            "alpha",
            Selector::Latest,
        )
        .expect("intact point")
        .expect("alpha is published");
    assert_eq!(
        payload_of(&selected),
        "alpha-01",
        "an undamaged transaction is read without verifying the whole pack"
    );
    let error = store
        .point(
            store.pin(Some(LAST)).expect("pin damaged cut"),
            "alpha",
            Selector::Latest,
        )
        .expect_err("a damaged referenced slice must fail closed");
    assert!(
        matches!(&error, Error::Corrupt(_) | Error::Storage(_)),
        "unexpected error: {error:?}"
    );
    assert!(
        matches!(store.info(), Err(Error::NeedsRecovery)),
        "the handle is poisoned after {error:?}"
    );
    println!(
        "packs damage evidence: sliced_tx=2 pack_bytes={damaged_len} loose_retained=true selected_tx1=ok referenced_tx2={error:?} poisoned=true"
    );
}
