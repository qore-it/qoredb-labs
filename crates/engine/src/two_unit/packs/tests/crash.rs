//! Crash-boundary helpers for the packed-unit tests.

use crate::two_unit::{CrashPoint, Unit, relocate, seal};
use crate::{Selector, VersionId};

use super::fixture::*;

pub(super) fn seal_crash(point: CrashPoint, test: &'static str) {
    for mode in MODES {
        let tmp = tempfile::tempdir().expect("tempdir");
        let baseline_root = tmp.path().join("baseline");
        let baseline = seed(&baseline_root, mode);
        let old = capture(&baseline_root);
        for raw in &old.locators {
            assert!(piece_of(raw, Unit::Odd).packed.is_none());
            assert!(!pack(&baseline_root, Unit::Odd, false).exists());
        }

        let control_root = tmp.path().join("control");
        copy_tree(&baseline_root, &control_root);
        {
            let mut store = reopen(&control_root);
            assert!(seal(&mut store, FIRST, LAST, Unit::Odd).expect("control seal"));
        }
        let published = capture(&control_root);
        let published_pack = file_bytes(&pack(&control_root, Unit::Odd, false));
        for raw in &published.locators {
            assert!(piece_of(raw, Unit::Odd).packed.is_some());
            assert!(piece_of(raw, Unit::Even).packed.is_none());
        }
        assert!(!pack(&control_root, Unit::Odd, true).exists());

        let case_root = tmp.path().join("case");
        copy_tree(&baseline_root, &case_root);
        let (status, log) = spawn_crash(test, &case_root, ChildOp::Seal, point);
        assert_aborted(status, test, ChildOp::Seal, point, &log);
        assert!(
            pack(&case_root, Unit::Odd, false).is_file(),
            "the seal copy must be durable before the locator update:\n{log}"
        );
        assert_eq!(
            file_bytes(&pack(&case_root, Unit::Odd, false)),
            published_pack,
            "the durable seal copy must match the control pack"
        );

        let expected = match point {
            CrashPoint::BeforePublish => &old,
            CrashPoint::AfterPublish => &published,
            CrashPoint::AfterFirstFragment => panic!("commit-only crash point"),
        };
        let observed = capture(&case_root);
        assert_eq!(
            observed.locators,
            expected.locators,
            "recovery must select the complete {} locator layout",
            point_label(point)
        );
        assert_info(&observed.info, &baseline.info);
        for raw in &observed.locators {
            let odd = piece_of(raw, Unit::Odd);
            assert_eq!(
                odd.packed.is_some(),
                point == CrashPoint::AfterPublish,
                "packed state must match the {} boundary",
                point_label(point)
            );
            assert!(!odd.relocated);
            assert!(piece_of(raw, Unit::Even).packed.is_none());
        }

        let mut store = reopen(&case_root);
        let retried = seal(&mut store, FIRST, LAST, Unit::Odd).expect("retry seal");
        assert_eq!(
            retried,
            point == CrashPoint::BeforePublish,
            "a retry publishes exactly once"
        );
        let cut = store.pin(None).expect("pin");
        for (index, raw) in published.locators.iter().enumerate() {
            assert_eq!(
                &locator_at(&store, cut, index as u64 + FIRST),
                raw,
                "published locator for transaction {}",
                index as u64 + FIRST
            );
        }
        assert_eq!(
            file_bytes(&pack(&case_root, Unit::Odd, false)),
            published_pack,
            "the retry must not overwrite the sealed pack"
        );
        assert!(
            !seal(&mut store, FIRST, LAST, Unit::Odd).expect("idempotent seal"),
            "a published seal stays idempotent"
        );
        assert_eq!(
            file_bytes(&pack(&case_root, Unit::Odd, false)),
            published_pack
        );
        assert_info(&store.info().expect("info"), &baseline.info);

        for (request, receipt) in baseline.requests.iter().zip(&baseline.receipts) {
            assert_eq!(
                store.commit(request).expect("receipt replay"),
                *receipt,
                "retry receipts must not change"
            );
        }
        let reference_store = reference(&tmp.path().join("reference"), mode, &baseline.requests);
        assert_reads(&store, &reference_store, HEAD);
        assert_audit(&store, &reference_store, HEAD);
        let alpha = store
            .point(
                store.pin(Some(FIRST)).expect("pin first cut"),
                "alpha",
                Selector::Exact(VersionId {
                    transaction: FIRST,
                    ordinal: 0,
                }),
            )
            .expect("point first transaction")
            .expect("alpha is published");
        assert_eq!(payload_of(&alpha), "alpha-01");
        println!(
            "packs seal crash evidence: mode={mode:?} point={} pack_durable=true retry_published={retried} repeat_noop=true head={} receipts=match",
            point_label(point),
            store.info().expect("info").head
        );
    }
}

pub(super) fn relocate_crash(point: CrashPoint, test: &'static str) {
    for mode in MODES {
        let tmp = tempfile::tempdir().expect("tempdir");
        let baseline_root = tmp.path().join("baseline");
        let baseline = seed(&baseline_root, mode);
        {
            let mut store = reopen(&baseline_root);
            assert!(seal(&mut store, FIRST, LAST, Unit::Odd).expect("baseline seal"));
        }
        let old = capture(&baseline_root);
        for raw in &old.locators {
            let odd = piece_of(raw, Unit::Odd);
            assert!(odd.packed.is_some() && !odd.relocated);
        }
        let old_pack = file_bytes(&pack(&baseline_root, Unit::Odd, false));

        let control_root = tmp.path().join("control");
        copy_tree(&baseline_root, &control_root);
        {
            let mut store = reopen(&control_root);
            assert!(relocate(&mut store, MOVED, Unit::Odd).expect("control relocation"));
        }
        let moved = capture(&control_root);
        for raw in &moved.locators {
            let odd = piece_of(raw, Unit::Odd);
            assert!(odd.packed.is_some(), "the whole pack stays packed");
            assert!(odd.relocated, "the whole pack must move");
        }
        let moved_pack = file_bytes(&pack(&control_root, Unit::Odd, true));
        assert_eq!(
            file_bytes(&pack(&control_root, Unit::Odd, false)),
            old_pack,
            "the former pack must remain for old readers"
        );

        let case_root = tmp.path().join("case");
        copy_tree(&baseline_root, &case_root);
        let (status, log) = spawn_crash(test, &case_root, ChildOp::Relocate, point);
        assert_aborted(status, test, ChildOp::Relocate, point, &log);
        assert!(
            pack(&case_root, Unit::Odd, true).is_file(),
            "the relocation copy must be durable before the locator update:\n{log}"
        );
        assert_eq!(
            file_bytes(&pack(&case_root, Unit::Odd, true)),
            moved_pack,
            "the durable relocation copy must match the control pack"
        );
        assert_eq!(
            file_bytes(&pack(&case_root, Unit::Odd, false)),
            old_pack,
            "the former pack must survive the relocation copy"
        );

        let expected = match point {
            CrashPoint::BeforePublish => &old,
            CrashPoint::AfterPublish => &moved,
            CrashPoint::AfterFirstFragment => panic!("commit-only crash point"),
        };
        let observed = capture(&case_root);
        assert_eq!(
            observed.locators,
            expected.locators,
            "recovery must select the complete {} pack layout",
            point_label(point)
        );
        assert_info(&observed.info, &baseline.info);

        let mut store = reopen(&case_root);
        let retried = relocate(&mut store, MOVED, Unit::Odd).expect("retry relocation");
        assert_eq!(
            retried,
            point == CrashPoint::BeforePublish,
            "a retry moves the pack exactly once"
        );
        let cut = store.pin(None).expect("pin");
        for (index, raw) in moved.locators.iter().enumerate() {
            assert_eq!(
                &locator_at(&store, cut, index as u64 + FIRST),
                raw,
                "relocated locator for transaction {}",
                index as u64 + FIRST
            );
        }
        for sequence in FIRST..=LAST {
            let odd = piece_at(&store, cut, sequence, Unit::Odd);
            assert!(odd.packed.is_some() && odd.relocated);
        }
        assert_eq!(
            file_bytes(&pack(&case_root, Unit::Odd, true)),
            moved_pack,
            "the retry must not overwrite the relocated pack"
        );
        assert_eq!(file_bytes(&pack(&case_root, Unit::Odd, false)), old_pack);
        assert!(
            !relocate(&mut store, MOVED, Unit::Odd).expect("idempotent relocation"),
            "a relocated pack stays idempotent"
        );
        assert_info(&store.info().expect("info"), &baseline.info);

        for (request, receipt) in baseline.requests.iter().zip(&baseline.receipts) {
            assert_eq!(
                store.commit(request).expect("receipt replay"),
                *receipt,
                "retry receipts must not change"
            );
        }
        let reference_store = reference(&tmp.path().join("reference"), mode, &baseline.requests);
        assert_reads(&store, &reference_store, HEAD);
        assert_audit(&store, &reference_store, HEAD);
        for sequence in FIRST..=LAST {
            let alpha = store
                .point(
                    store.pin(Some(sequence)).expect("pin cut"),
                    "alpha",
                    Selector::Exact(VersionId {
                        transaction: sequence,
                        ordinal: 0,
                    }),
                )
                .expect("point relocated transaction")
                .expect("alpha is published");
            assert_eq!(payload_of(&alpha), format!("alpha-{sequence:02}"));
        }
        let even = piece_at(&store, cut, FIRST, Unit::Even);
        assert!(even.packed.is_none(), "unit Even stays loose");
        println!(
            "packs relocation crash evidence: mode={mode:?} point={} copy_durable=true retry_published={retried} repeat_noop=true whole_pack=true head={} receipts=match",
            point_label(point),
            store.info().expect("info").head
        );
    }
}
