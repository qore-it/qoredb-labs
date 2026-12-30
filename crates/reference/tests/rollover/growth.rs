//! Add capacity, exercise failed switches and replace one old unit in a second format.

use super::codec::{Ordinal, sha256};
use super::directory::{DOMAIN, RUN_SIZE, Refusal, Store, UnitDesc, Work};
use super::format::{Format, Record};
use super::support::{Checks, measure_row, open_verify, segment_records};
use serde_json::Value;
use std::fs;
use std::path::Path;

pub struct GrowthResult {
    pub final_store: Store,
    pub old_path: String,
    pub growth: Vec<Value>,
}

pub fn run(
    root: &Path,
    all: &[Record],
    checks: &mut Checks,
    build_work: &mut Work,
    verify_work: &mut Work,
) -> GrowthResult {
    let mut growth = Vec::new();
    let mut create_work = Work::default();
    let mut store = Store::create(
        root,
        DOMAIN,
        Format::V1,
        "units/seg-0.v1",
        &segment_records(all, 0),
        &mut create_work,
    )
    .unwrap();
    build_work.add(&create_work);
    let (row, row_work) = measure_row(root, all, 1, checks);
    growth.push(row);
    verify_work.add(&row_work);

    for segment in 1..=3u128 {
        let format = if segment == 1 { Format::V1 } else { Format::V2 };
        let extension = if format == Format::V1 { "v1" } else { "v2" };
        let path = format!("units/seg-{segment}.{extension}");
        let slice = segment_records(all, segment);
        let mut work = Work::default();
        let desc = store
            .stage_unit(Ordinal(segment), format, &path, &slice, &mut work)
            .unwrap();
        let mut units = store.selector.units.clone();
        units.push(desc);
        let revision = store.revision + 1;
        store
            .write_selector_revision(revision, units, &mut work)
            .unwrap();
        let expected_len = usize::try_from((segment + 1) * RUN_SIZE).unwrap();
        store
            .try_select(revision, &all[..expected_len], &mut work)
            .unwrap();
        build_work.add(&work);
        let (row, row_work) = measure_row(root, all, segment as u64 + 1, checks);
        growth.push(row);
        verify_work.add(&row_work);
    }
    assert_eq!(store.revision, 4);
    assert_eq!(store.selector.units.len(), 4);

    // Replace old V1 unit 1 at a different local path with V2.
    let old_desc = store.selector.units[1].clone();
    let old_path = old_desc.path.clone();
    assert_eq!(old_desc.format, Format::V1);
    let replacement_path = "units/moved/seg-1.v2";
    let segment_one = segment_records(all, 1);
    let candidate_rev = store.revision + 1;
    let mut stage_work = Work::default();
    let replacement_desc = store
        .stage_unit(
            Ordinal(1),
            Format::V2,
            replacement_path,
            &segment_one,
            &mut stage_work,
        )
        .unwrap();
    let mut candidate_units = store.selector.units.clone();
    candidate_units[1] = replacement_desc.clone();
    store
        .write_selector_revision(candidate_rev, candidate_units, &mut stage_work)
        .unwrap();
    build_work.add(&stage_work);

    // Interrupt before selection: pointer still revision 4 and V1 remains selected.
    let mut before_work = Work::default();
    let before_store = open_verify(root, all, checks, &mut before_work);
    assert_eq!(before_store.revision, 4);
    assert_eq!(before_store.selector.units[1].format, Format::V1);
    assert_eq!(before_store.selector.units[1].path, old_path);
    verify_work.add(&before_work);
    checks.interrupts_before_selection += 1;

    // Poison unselected bytes; a failed switch must not adopt or damage selection.
    fs::write(root.join(replacement_path), b"unselected-corruption").unwrap();
    let mut corrupt_work = Work::default();
    assert!(matches!(
        store.try_select(candidate_rev, all, &mut corrupt_work),
        Err(Refusal::DigestMismatch)
    ));
    build_work.add(&corrupt_work);
    checks.failed_switches += 1;
    checks.rejected_corrupt += 1;

    let mut after_fail_work = Work::default();
    let after_fail = open_verify(root, all, checks, &mut after_fail_work);
    assert_eq!(after_fail.revision, 4);
    verify_work.add(&after_fail_work);
    checks.unselected_not_adopted += 1;

    fs::remove_file(root.join(replacement_path)).unwrap();
    let mut missing_work = Work::default();
    assert!(matches!(
        store.try_select(candidate_rev, all, &mut missing_work),
        Err(Refusal::MissingSelectedFile(ref path)) if path == replacement_path
    ));
    build_work.add(&missing_work);
    checks.failed_switches += 1;
    checks.rejected_missing += 1;

    let gap_units = vec![
        store.selector.units[0].clone(),
        store.selector.units[2].clone(),
        store.selector.units[3].clone(),
    ];
    let mut gap_work = Work::default();
    store
        .write_selector_revision(6, gap_units, &mut gap_work)
        .unwrap();
    assert!(matches!(
        store.try_select(6, all, &mut gap_work),
        Err(Refusal::Gap)
    ));
    build_work.add(&gap_work);
    checks.failed_switches += 1;
    checks.rejected_gap += 1;

    let unit0_bytes = fs::read(root.join("units/seg-0.v1")).unwrap();
    let unit0_digest = sha256(&unit0_bytes);
    let unit0_len = unit0_bytes.len() as u64;
    fs::write(root.join(replacement_path), &unit0_bytes).unwrap();
    let swapped_desc = UnitDesc {
        segment: Ordinal(1),
        format: Format::V1,
        path: replacement_path.to_owned(),
        digest: unit0_digest,
        bytes: unit0_len,
        records: 3,
    };
    let mut swapped_units = store.selector.units.clone();
    swapped_units[1] = swapped_desc;
    let mut swap_work = Work::default();
    store
        .write_selector_revision(7, swapped_units, &mut swap_work)
        .unwrap();
    assert!(matches!(
        store.try_select(7, all, &mut swap_work),
        Err(Refusal::WrongSegment)
    ));
    build_work.add(&swap_work);
    checks.failed_switches += 1;
    checks.rejected_swapped += 1;

    let mut fix_work = Work::default();
    let fixed_desc = store
        .stage_unit(
            Ordinal(1),
            Format::V2,
            replacement_path,
            &segment_one,
            &mut fix_work,
        )
        .unwrap();
    assert_eq!(fixed_desc, replacement_desc);
    build_work.add(&fix_work);
    let mut select_work = Work::default();
    store
        .try_select(candidate_rev, all, &mut select_work)
        .unwrap();
    assert_eq!(store.revision, 5);
    build_work.add(&select_work);

    // Interrupt after selection, before retiring the predecessor.
    let mut after_select_work = Work::default();
    let after_select = open_verify(root, all, checks, &mut after_select_work);
    assert_eq!(after_select.revision, 5);
    assert_eq!(after_select.selector.units[1].format, Format::V2);
    assert_eq!(after_select.selector.units[1].path, replacement_path);
    assert!(root.join(&old_path).exists());
    verify_work.add(&after_select_work);
    checks.interrupts_after_selection += 1;

    let mut retire_work = Work::default();
    after_select.retire(&old_path, &mut retire_work).unwrap();
    build_work.add(&retire_work);
    checks.retirements += retire_work.retirements;
    assert!(!root.join(&old_path).exists());

    let mut stale_sel_work = Work::default();
    assert!(matches!(
        Store::open_at_revision(root, DOMAIN, 4, &mut stale_sel_work),
        Err(Refusal::StaleSelection)
    ));
    checks.stale_selection_refusals += 1;

    let mut final_work = Work::default();
    let final_store = open_verify(root, all, checks, &mut final_work);
    assert_eq!(final_store.revision, 5);
    assert_eq!(final_store.head(), Ordinal(12));
    verify_work.add(&final_work);
    checks.restarts += 1;
    GrowthResult {
        final_store,
        old_path,
        growth,
    }
}
