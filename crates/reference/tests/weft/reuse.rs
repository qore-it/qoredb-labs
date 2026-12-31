use super::support::{
    address_span, assert_clean_store, counts, extent_count, input, measure_index, work_value,
};
use qoredb_reference::next::{Encoding, Engine, IndexLayout, Layout, Placement};
use serde_json::{Value, json};
use std::path::Path;

pub(super) struct Reuse {
    pub detail: Value,
    pub stable: Value,
}

use super::mode_name;

struct Fixed {
    heights: [u32; 3],
    pairs: u64,
    files: usize,
    apparent: u64,
    span: u64,
}

fn repeat_one(
    db: &mut Engine,
    root: &Path,
    mode: IndexLayout,
    position: u64,
    iterations: u64,
    expected: &[qoredb_reference::next::Decision],
    fixed: &Fixed,
) -> u64 {
    let start = db.work();
    let mut verifications = 0;
    for i in 0..iterations {
        let before = db.work();
        let placement = if i.is_multiple_of(2) {
            Placement::Hot
        } else {
            Placement::Online
        };
        let encoding = if i % 4 < 2 {
            Encoding::Json
        } else {
            Encoding::Framed
        };
        let pack = db.relocate(position, placement, encoding).unwrap();
        let after = db.work();
        assert_eq!(after.index_syncs - before.index_syncs, 1);
        assert_eq!(pack.first, position);
        assert_eq!(pack.decisions, 3);
        assert_eq!(
            after.index_writes - before.index_writes,
            u64::from(fixed.heights[0])
        );
        assert_eq!(
            after.index_retired - before.index_retired,
            u64::from(fixed.heights[0])
        );
        match mode {
            IndexLayout::Paired | IndexLayout::Darn => {
                assert!(
                    after.index_reused > before.index_reused,
                    "paired reuse missing at iteration {i}"
                );
                assert_eq!(db.index_pairs(), fixed.pairs);
            }
            IndexLayout::Loose | IndexLayout::Compact => {
                assert_eq!(after.index_reused, before.index_reused);
            }
        }
        let measured = measure_index(root);
        assert_eq!(measured.files, fixed.files);
        if mode == IndexLayout::Paired {
            assert_eq!(measured.apparent_bytes, fixed.apparent);
        }
        if i % 8 == 0 {
            assert_eq!(
                db.decision(position).unwrap(),
                expected[position as usize - 1]
            );
        }
        if i % 10 == 0 {
            db.verify_pack(position).unwrap();
            verifications += 1;
        }
    }
    let end = db.work();
    let reused = end.index_reused - start.index_reused;
    if mode == IndexLayout::Paired {
        assert!(
            reused >= iterations,
            "expected at least one reuse per relocation"
        );
        assert!(reused >= 32, "paired reuse count below 32: {reused}");
    } else {
        assert_eq!(reused, 0);
    }
    assert_eq!(db.index_pairs(), fixed.pairs);
    assert_eq!(measure_index(root).files, fixed.files);
    assert!(verifications > 0);
    reused
}

pub(super) fn run(root: &Path, mode: IndexLayout) -> Reuse {
    let mut db = Engine::create_with_index(Layout::local(root), mode).unwrap();
    assert_eq!(db.index_layout(), mode);
    assert_eq!(db.index_pairs(), 0);
    let base = db.pin("main", None).unwrap();
    let mut expected = vec![];
    for pack in 0..5 {
        let group: Vec<_> = (1..=3).map(|j| input(&base, 3 * pack + j)).collect();
        expected.extend(db.transact_batch(&group).unwrap());
    }
    assert_eq!(expected.len(), 15);
    let info = db.info().unwrap();
    assert_eq!((info.packs, info.decisions, info.committed), (5, 15, 15));
    let pinned = db.pin("main", None).unwrap();
    let pairs = db.index_pairs();
    if mode == IndexLayout::Paired {
        assert!(pairs > 0);
    } else {
        assert_eq!(pairs, 0);
    }
    let population_measure = measure_index(root);
    let population_work = db.work();
    let fixed = Fixed {
        heights: info.heights,
        pairs,
        files: population_measure.files,
        apparent: population_measure.apparent_bytes,
        span: address_span(mode, pairs),
    };
    assert_clean_store(root);

    let reuses_first = repeat_one(&mut db, root, mode, 1, 40, &expected, &fixed);
    let first_measure = measure_index(root);
    let first_work = db.work();
    let first_pairs = db.index_pairs();
    assert_eq!(first_pairs, pairs);

    drop(db);
    let mut db = Engine::open(root).unwrap();
    assert_eq!(db.index_layout(), mode);
    assert_eq!(db.index_pairs(), pairs);
    assert_eq!(
        db.get(&pinned, "inventory/0001").unwrap().as_ref(),
        Some(&expected[0].events[0])
    );
    assert_eq!(db.feed(&pinned, 0, 5).unwrap(), expected[..5]);

    let reuses_second = repeat_one(&mut db, root, mode, 13, 40, &expected, &fixed);
    assert_eq!(reuses_first, reuses_second);
    let second_measure = measure_index(root);
    let second_work = db.work();
    let final_pairs = db.index_pairs();
    assert_eq!(final_pairs, pairs);
    assert_eq!(db.pin("main", None).unwrap(), pinned);
    assert_eq!(db.info().unwrap().decisions, 15);

    let before_early = db.work();
    assert_eq!(db.decision(1).unwrap(), expected[0]);
    let after_early = db.work();
    assert_eq!(
        after_early.index_reads - before_early.index_reads,
        u64::from(info.heights[0])
    );
    assert_eq!(after_early.pack_reads - before_early.pack_reads, 1);

    let before_late = db.work();
    assert_eq!(db.decision(15).unwrap(), expected[14]);
    let after_late = db.work();
    assert_eq!(
        after_late.index_reads - before_late.index_reads,
        u64::from(info.heights[0])
    );
    assert_eq!(after_late.pack_reads - before_late.pack_reads, 1);

    assert_eq!(db.verify_pack(1).unwrap().first, 1);
    assert_eq!(db.verify_pack(13).unwrap().first, 13);
    assert_eq!(db.info().unwrap().decisions, 15);
    assert_clean_store(root);
    let final_measure = measure_index(root);
    assert_eq!(final_measure.files, fixed.files);
    let final_span = address_span(mode, final_pairs);
    assert_eq!(final_span, fixed.span);

    let detail = json!({
        "layout": mode_name(mode),
        "packs": info.packs,
        "decisions": info.decisions,
        "heights": info.heights,
        "pack_positions": [1, 13],
        "relocations_per_pack": 40,
        "pairs_before": pairs,
        "pairs_after": final_pairs,
        "extents": extent_count(final_pairs),
        "address_span_bytes": final_span,
        "population_measure": {
            "index_bin_files": population_measure.files,
            "index_apparent_bytes": population_measure.apparent_bytes,
            "index_allocated_bytes": population_measure.allocated_bytes,
        },
        "first_measure": {
            "index_bin_files": first_measure.files,
            "index_apparent_bytes": first_measure.apparent_bytes,
            "index_allocated_bytes": first_measure.allocated_bytes,
        },
        "second_measure": {
            "index_bin_files": second_measure.files,
            "index_apparent_bytes": second_measure.apparent_bytes,
            "index_allocated_bytes": second_measure.allocated_bytes,
        },
        "final_measure": {
            "index_bin_files": final_measure.files,
            "index_apparent_bytes": final_measure.apparent_bytes,
            "index_allocated_bytes": final_measure.allocated_bytes,
        },
        "population_work": work_value(population_work),
        "first_work": work_value(first_work),
        "second_work": work_value(second_work),
        "reuses_first": reuses_first,
        "reuses_second": reuses_second,
        "bounded_lookup": true,
        "scratch_files": 0,
        "verified": true,
    });

    let stable = json!({
        "layout": mode_name(mode),
        "packs": info.packs,
        "decisions": info.decisions,
        "heights": info.heights,
        "pack_positions": [1, 13],
        "relocations_per_pack": 40,
        "pairs_before": pairs,
        "pairs_after": final_pairs,
        "extents": extent_count(final_pairs),
        "index_bin_files_before": population_measure.files,
        "index_bin_files_after": final_measure.files,
        "reuses_first": reuses_first,
        "reuses_second": reuses_second,
        "extent_growth": final_pairs != pairs,
        "bounded_lookup": true,
        "scratch_files": 0,
        "verified": true,
        "population_work": counts(population_work),
        "first_work": counts(first_work),
        "second_work": counts(second_work),
    });

    Reuse { detail, stable }
}
