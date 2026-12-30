//! Growth, replacement, interrupted selection and admission phases.

use super::codec::Ordinal;
use super::format::{Format, Record};
use super::lease::InterleaveUpdate;
use super::ops::locate_leaf;
use super::scenario::{Run, segment_records};
use super::schema::{DOMAIN, LeaseWork, MAX_LIVE_BORROWS, Refusal};
use super::tree::PageKind;
use std::fs;
use std::path::Path;

#[derive(Clone, Copy)]
pub struct GrowthState {
    pub r1: u64,
    pub r2: u64,
    pub r3: u64,
    pub abandoned: u64,
    pub crossed_attempts: u32,
    pub crossed_revision: u64,
}

pub fn run(run: &mut Run, root: &Path, all: &[Record], r1: u64) -> GrowthState {
    let mut r2: Option<u64> = None;
    let mut r3: Option<u64> = None;
    let mut abandoned: Option<u64> = None;

    for segment in 1..=64u128 {
        if segment == 20 {
            let old_revision = run.store.state.root.revision;
            let old_segments = run.store.state.root.segments;
            let path = format!("units/u-{segment:04}-r{}.v2", old_revision + 1);
            let records = segment_records(all, segment);
            let staged = run
                .store
                .stage_update(Ordinal(segment), Format::V2, &path, &records)
                .expect("stage interrupted add");
            assert_eq!(staged.candidate.segments, old_segments + 1);
            run.reopen("interrupted-before-selection");
            assert_eq!(run.store.state.root.revision, old_revision);
            assert_eq!(run.store.state.root.segments, old_segments);
            assert!(!run.store.state.unselected.is_empty());
            let cleaned = run
                .store
                .collect_unselected()
                .expect("clean unselected attempt");
            run.checks.unselected_cleaned += cleaned.deleted;
            run.checks.interrupted_before_selection += 1;
            let rev = run.store.state.root.revision + 1;
            let path = format!("units/u-{segment:04}-r{rev}.v2");
            run.update(all, segment, Format::V2, &path);
        } else {
            let rev = run.store.state.root.revision + 1;
            let path = format!("units/u-{segment:04}-r{rev}.v2");
            run.update(all, segment, Format::V2, &path);
        }
        if segment == 4 {
            let reader = run.acquire(4, "reader-r2-stalled");
            assert_eq!(reader.pages, 3);
            r2 = Some(reader.handle);
            let mut probe = LeaseWork::default();
            let (_, before) =
                locate_leaf(root, DOMAIN, &run.store.state.root, Ordinal(4), &mut probe)
                    .expect("probe independent child subtree");
            run.query_work.add(&probe);
            let rev = run.store.state.root.revision + 1;
            let path = format!("units/u-0000-r{rev}.v2");
            run.update(all, 0, Format::V2, &path);
            let mut after_probe = LeaseWork::default();
            let (_, after) = locate_leaf(
                root,
                DOMAIN,
                &run.store.state.root,
                Ordinal(4),
                &mut after_probe,
            )
            .expect("probe independent child subtree after replacement");
            run.query_work.add(&after_probe);
            assert_ne!(before[0], after[0]);
            assert_eq!(before[1..], after[1..]);
            assert!(root.join(&after.last().expect("unit page").path).exists());
            run.checks.independent_subtree_checks += 1;
        }
        if segment == 8 {
            let rev = run.store.state.root.revision + 1;
            let path = format!("units/u-0001-r{rev}.v1");
            run.update(all, 1, Format::V1, &path);
        }
        if segment == 16 {
            let reader = run.acquire(16, "reader-r3-stalled");
            assert_eq!(reader.pages, 4);
            r3 = Some(reader.handle);
            let rev = run.store.state.root.revision + 1;
            let path = format!("units/u-0000-r{rev}.v1");
            run.update(all, 0, Format::V1, &path);
        }
        if segment == 32 {
            let rev = run.store.state.root.revision + 1;
            let path = format!("units/u-0004-r{rev}.v1");
            run.update(all, 4, Format::V1, &path);
        }
        if segment == 48 {
            let rev = run.store.state.root.revision + 1;
            let path = format!("units/u-0001-r{rev}.v2");
            run.update(all, 1, Format::V2, &path);
        }
        if segment == 64 {
            let reader = run.acquire(2, "abandoned-attempt");
            assert_eq!(reader.pages, 5);
            run.store
                .set_abandoned(reader.handle, true)
                .expect("mark abandoned");
            run.checks.abandoned_leased += 1;
            abandoned = Some(reader.handle);
            let rev = run.store.state.root.revision + 1;
            let path = format!("units/u-0002-r{rev}.v1");
            run.update(all, 2, Format::V1, &path);
        }
    }
    assert_eq!(run.height_changes.len(), 3);
    assert_eq!(run.store.state.root.height, 4);
    assert_eq!(run.store.state.root.segments, 65);

    // Acquisition racing an update validates the selector and restarts.
    let mut branch_probe = LeaseWork::default();
    let (_, branch_before) = locate_leaf(
        root,
        DOMAIN,
        &run.store.state.root,
        Ordinal(64),
        &mut branch_probe,
    )
    .expect("probe independent segment-64 subtree");
    run.query_work.add(&branch_probe);
    let rev = run.store.state.root.revision + 1;
    let interleaved_path = format!("units/u-0000-r{rev}.v2");
    let interleaved_acq = run
        .store
        .acquire_path_interleaved(
            Ordinal(3),
            "reader-crossed-update",
            InterleaveUpdate {
                segment: Ordinal(0),
                format: Format::V2,
                path: interleaved_path,
                records: segment_records(all, 0),
            },
        )
        .expect("interleaved acquisition");
    assert_eq!(interleaved_acq.attempts, 2);
    let (interleaved_update, retired, abandoned_files) = interleaved_acq
        .interleaved_update
        .expect("interleaved update outcome");
    run.checks.retired_pages += retired.deleted;
    run.checks.retire_deferred_checks += u64::from(retired.deferred > 0);
    run.checks.unselected_cleaned += abandoned_files.deleted;
    run.record_event(&interleaved_update);
    let mut branch_after = LeaseWork::default();
    let (_, branch_pages) = locate_leaf(
        root,
        DOMAIN,
        &run.store.state.root,
        Ordinal(64),
        &mut branch_after,
    )
    .expect("probe independent segment-64 subtree after mutation");
    run.query_work.add(&branch_after);
    assert_ne!(branch_before[0], branch_pages[0]);
    assert_eq!(branch_before[1..], branch_pages[1..]);
    assert!(
        root.join(&branch_pages.last().expect("branch unit").path)
            .exists()
    );
    run.checks.independent_subtree_checks += 1;
    run.checks.acquisition_restarts += 1;
    run.checks.stale_acquisition_counterexamples += 1;
    let crossed_release = run.release(interleaved_acq.handle);
    assert!(crossed_release.existed);

    // Interruption after selection, before retirement.
    {
        let rev = run.store.state.root.revision + 1;
        let path = format!("units/u-0003-r{rev}.v1");
        let records = segment_records(all, 3);
        let staged = run
            .store
            .stage_update(Ordinal(3), Format::V1, &path, &records)
            .expect("stage replacement for interrupted select");
        let outcome = run
            .store
            .select_update(staged)
            .expect("select without retire");
        run.record_event(&outcome);
        run.reopen("interrupted-after-selection-before-retire");
        assert!(!run.store.state.retired.is_empty());
        let retire = run.store.retire_due().expect("retire after reopen");
        run.checks.retired_pages += retire.deleted;
        if retire.deferred > 0 {
            run.checks.retire_deferred_checks += 1;
        }
        run.checks.interrupted_after_selection += 1;
    }

    // Failed selection with corrupt staged unit, then a valid replacement.
    {
        let rev = run.store.state.root.revision + 1;
        let path = format!("units/u-0016-r{rev}.v1");
        let records = segment_records(all, 16);
        let staged = run
            .store
            .stage_update(Ordinal(16), Format::V1, &path, &records)
            .expect("stage replacement of segment 16");
        let unit_path = staged
            .created
            .iter()
            .find(|page| page.kind == PageKind::Unit)
            .expect("staged unit")
            .path
            .clone();
        let unit_bytes = fs::read(root.join(&unit_path)).expect("staged unit bytes");
        let mut corrupt = unit_bytes.clone();
        let last = corrupt.len() - 1;
        corrupt[last] ^= 0x01;
        fs::write(root.join(&unit_path), &corrupt).expect("corrupt staged unit");
        let root_before = run.store.state.root.clone();
        assert!(matches!(
            run.store.select_update(staged),
            Err(Refusal::DigestMismatch)
        ));
        assert_eq!(run.store.state.root, root_before);
        run.checks.failed_selection_refusals += 1;
        let cleaned = run
            .store
            .collect_unselected()
            .expect("clean failed candidate");
        run.checks.unselected_cleaned += cleaned.deleted;
        assert_eq!(run.store.state.root, root_before);
        let rev = run.store.state.root.revision + 1;
        let path = format!("units/u-0016-r{rev}.v1");
        run.update(all, 16, Format::V1, &path);
    }

    // Budget admission fills, duplicate release and unknown release.
    let extra_a = run.acquire(5, "budget-fill-a").handle;
    let extra_b = run.acquire(6, "budget-fill-b").handle;
    assert_eq!(run.store.state.leases_len(), MAX_LIVE_BORROWS);
    run.checks.borrow_budget_fills += 1;
    assert!(matches!(
        run.store.acquire_path(Ordinal(7), "budget-full-refusal"),
        Err(Refusal::BorrowBudgetFull)
    ));
    run.checks.borrow_budget_refusals += 1;
    assert!(run.release(extra_a).existed);
    assert!(!run.release(extra_a).existed);
    run.checks.duplicate_release_checks += 1;
    assert!(matches!(
        run.store.release(0),
        Err(Refusal::UnknownLease(0))
    ));
    let extra_c = run.acquire(7, "budget-fill-c").handle;
    assert!(!run.release(extra_a).existed);
    assert!(run.store.state.leases.contains_key(&extra_c));
    run.checks.duplicate_release_checks += 1;
    assert!(run.release(extra_b).existed);
    assert!(run.release(extra_c).existed);
    assert_eq!(run.store.state.leases_len(), 4);
    run.reopen("after-budget-and-duplicate-release");
    assert_eq!(run.store.state.leases_len(), 4);

    GrowthState {
        r1,
        r2: r2.expect("r2 handle"),
        r3: r3.expect("r3 handle"),
        abandoned: abandoned.expect("abandoned handle"),
        crossed_attempts: interleaved_acq.attempts,
        crossed_revision: interleaved_acq.revision,
    }
}
