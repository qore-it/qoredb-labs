use super::support::{
    Strategy, assert_delta, assert_work, counts, create, delta, layout_name, logical_delta,
    logical_work, method_name, open, pack_stable, reconcile, reconcile_delta, structural,
};
use super::weft_support::{
    address_span, assert_clean_store, decisions_value, extent_count, input, measure_index,
    normalized,
};
use qoredb_goals::canonical::sha256_hex;
use qoredb_reference::next::{BankWrite, Decision, Encoding, Engine, Placement, Work};
use serde_json::{Value, json};
use std::path::Path;

pub(super) struct Reuse {
    pub detail: Value,
    pub stable: Value,
    pub logical: Value,
    pub logical_sha256: String,
    pub phases: Value,
}

#[derive(Clone)]
struct WorkView {
    counts: Value,
    reconcile: Value,
    logical: Value,
}

struct Repeat {
    reuses: u64,
    logical: Value,
    work: Value,
    reconcile: Value,
    verified: u64,
    last_pack: Value,
}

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
    strategy: Strategy,
    position: u64,
    iterations: u64,
    expected: &[Decision],
    fixed: &Fixed,
) -> (Repeat, Work) {
    let start = db.work();
    let mut verifications = 0;
    let mut last_pack = Value::Null;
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
        assert_eq!(after.index_repair_syncs - before.index_repair_syncs, 0);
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
        assert!(
            after.index_reused > before.index_reused,
            "paired reuse missing at iteration {i}"
        );
        assert_eq!(db.index_pairs(), fixed.pairs);
        assert_delta(before, after, strategy.method == BankWrite::Compare);
        if strategy.method == BankWrite::Whole {
            assert_eq!(after.index_partial_pages - before.index_partial_pages, 0);
        }
        let measured = measure_index(root);
        assert_eq!(measured.files, fixed.files);
        assert_eq!(measured.apparent_bytes, fixed.apparent);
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
        last_pack = pack_stable(&pack);
    }
    let end = db.work();
    let reused = end.index_reused - start.index_reused;
    assert!(
        reused >= iterations,
        "expected at least one reuse per relocation: {reused}"
    );
    assert_eq!(db.index_pairs(), fixed.pairs);
    assert_eq!(measure_index(root).files, fixed.files);
    assert!(verifications > 0);
    if strategy.method == BankWrite::Whole {
        assert_eq!(end.index_partial_pages, start.index_partial_pages);
    } else {
        assert!(
            end.index_partial_pages > start.index_partial_pages,
            "no partial bank writes across repeated relocations"
        );
        assert!(end.index_write_bytes < end.index_frame_bytes);
    }
    assert_delta(start, end, strategy.method == BankWrite::Compare);
    (
        Repeat {
            reuses: reused,
            logical: logical_delta(start, end),
            work: delta(start, end),
            reconcile: reconcile_delta(start, end),
            verified: verifications,
            last_pack,
        },
        end,
    )
}

fn view(before: Work, after: Work) -> WorkView {
    WorkView {
        counts: delta(before, after),
        reconcile: reconcile_delta(before, after),
        logical: logical_delta(before, after),
    }
}

pub(super) fn run(root: &Path, strategy: Strategy) -> Reuse {
    let mut db = create(root, strategy);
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
    assert!(pairs > 0);
    let population_measure = measure_index(root);
    let population_work = db.work();
    assert_delta(
        Work::default(),
        population_work,
        strategy.method == BankWrite::Compare,
    );
    let fixed = Fixed {
        heights: info.heights,
        pairs,
        files: population_measure.files,
        apparent: population_measure.apparent_bytes,
        span: address_span(strategy.layout, pairs),
    };
    assert_clean_store(root);

    let (first, first_work) = repeat_one(&mut db, root, strategy, 1, 40, &expected, &fixed);
    let first_measure = measure_index(root);
    let first_pairs = db.index_pairs();
    assert_eq!(first_pairs, pairs);

    drop(db);
    let mut db = open(root, strategy);
    assert_eq!(db.index_pairs(), pairs);
    let cold_open = db.work();
    assert_delta(Work::default(), cold_open, false);
    assert_eq!(cold_open.pack_reads, 1);
    assert!(
        cold_open.index_reads <= 3 + u64::from(info.heights[0] + info.heights[1]),
        "unbounded cold recovery"
    );
    let reopen_measure = measure_index(root);
    assert_eq!(reopen_measure.files, fixed.files);
    assert_eq!(reopen_measure.apparent_bytes, fixed.apparent);

    let before_cold = db.work();
    assert_eq!(
        db.get(&pinned, "inventory/0001").unwrap().as_ref(),
        Some(&expected[0].events[0])
    );
    assert_eq!(db.feed(&pinned, 0, 5).unwrap(), expected[..5]);
    let cold_before_first = db.work();
    assert_eq!(db.decision(1).unwrap(), expected[0]);
    let cold_after_first = db.work();
    assert_eq!(
        cold_after_first.index_reads - cold_before_first.index_reads,
        u64::from(info.heights[0])
    );
    assert_eq!(
        cold_after_first.pack_reads - cold_before_first.pack_reads,
        1
    );
    assert_delta(cold_before_first, cold_after_first, false);
    let cold_before_last = db.work();
    assert_eq!(db.decision(15).unwrap(), expected[14]);
    let cold_after_last = db.work();
    assert_eq!(
        cold_after_last.index_reads - cold_before_last.index_reads,
        u64::from(info.heights[0])
    );
    assert_eq!(cold_after_last.pack_reads - cold_before_last.pack_reads, 1);
    assert_delta(cold_before_last, cold_after_last, false);
    let cold_reads = view(before_cold, db.work());
    assert_delta(before_cold, db.work(), false);

    let (second, second_work) = repeat_one(&mut db, root, strategy, 13, 40, &expected, &fixed);
    assert_eq!(first.reuses, second.reuses);
    let second_measure = measure_index(root);
    let final_pairs = db.index_pairs();
    assert_eq!(final_pairs, pairs);
    assert_eq!(db.pin("main", None).unwrap(), pinned);
    assert_eq!(db.info().unwrap().decisions, 15);

    let before_warm = db.work();
    let warm_before_early = db.work();
    assert_eq!(db.decision(1).unwrap(), expected[0]);
    let warm_after_early = db.work();
    assert_eq!(
        warm_after_early.index_reads - warm_before_early.index_reads,
        u64::from(info.heights[0])
    );
    assert_eq!(
        warm_after_early.pack_reads - warm_before_early.pack_reads,
        1
    );
    assert_delta(warm_before_early, warm_after_early, false);
    let warm_before_late = db.work();
    assert_eq!(db.decision(15).unwrap(), expected[14]);
    let warm_after_late = db.work();
    assert_eq!(
        warm_after_late.index_reads - warm_before_late.index_reads,
        u64::from(info.heights[0])
    );
    assert_eq!(warm_after_late.pack_reads - warm_before_late.pack_reads, 1);
    assert_delta(warm_before_late, warm_after_late, false);
    let warm_reads = view(before_warm, db.work());
    assert_eq!(db.verify_pack(1).unwrap().first, 1);
    assert_eq!(db.verify_pack(13).unwrap().first, 13);
    assert_eq!(db.info().unwrap().decisions, 15);
    assert_clean_store(root);
    let final_measure = measure_index(root);
    assert_eq!(final_measure.files, fixed.files);
    assert_eq!(final_measure.apparent_bytes, fixed.apparent);
    let final_span = address_span(strategy.layout, final_pairs);
    assert_eq!(final_span, fixed.span);
    let final_work = db.work();
    assert_work(final_work);
    let verification = first.verified + second.verified + 2;

    let logical = json!({
        "decisions": decisions_value(&expected),
        "heights": info.heights,
        "pack_positions": [1, 13],
        "relocations_per_pack": 40,
        "pack1": first.last_pack.clone(),
        "pack13": second.last_pack.clone(),
        "pinned": normalized(&pinned),
        "population": logical_work(population_work),
        "first": first.logical.clone(),
        "cold_open": logical_work(cold_open),
        "cold": cold_reads.logical.clone(),
        "second": second.logical.clone(),
        "warm": warm_reads.logical.clone(),
        "verification": verification,
    });
    let logical_sha256 = sha256_hex(&serde_json::to_vec(&logical).unwrap());
    let phases = json!({
        "population": logical_work(population_work),
        "first": first.logical.clone(),
        "cold_open": logical_work(cold_open),
        "cold": cold_reads.logical.clone(),
        "second": second.logical.clone(),
        "warm": warm_reads.logical.clone(),
    });

    let detail = json!({
        "layout": layout_name(strategy.layout),
        "bank_write": method_name(strategy.method),
        "packs": info.packs,
        "decisions": info.decisions,
        "committed": info.committed,
        "events": info.events,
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
        "reopen_measure": {
            "index_bin_files": reopen_measure.files,
            "index_apparent_bytes": reopen_measure.apparent_bytes,
            "index_allocated_bytes": reopen_measure.allocated_bytes,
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
        "population_work": counts(population_work),
        "population_reconcile": reconcile(population_work),
        "first_work": counts(first_work),
        "first_delta": first.work.clone(),
        "first_reconcile": first.reconcile.clone(),
        "cold_open_work": counts(cold_open),
        "cold_open_reconcile": reconcile(cold_open),
        "cold_work": cold_reads.counts.clone(),
        "cold_reconcile": cold_reads.reconcile.clone(),
        "second_work": counts(second_work),
        "second_delta": second.work.clone(),
        "second_reconcile": second.reconcile.clone(),
        "warm_work": warm_reads.counts.clone(),
        "warm_reconcile": warm_reads.reconcile.clone(),
        "final_work": counts(final_work),
        "final_reconcile": reconcile(final_work),
        "reuses_first": first.reuses,
        "reuses_second": second.reuses,
        "cold_and_warm": true,
        "bounded_lookup": true,
        "scratch_files": 0,
        "verified": true,
        "verification": verification,
        "logical_sha256": logical_sha256,
    });

    let stable = json!({
        "layout": layout_name(strategy.layout),
        "bank_write": method_name(strategy.method),
        "packs": info.packs,
        "decisions": info.decisions,
        "heights": info.heights,
        "pack_positions": [1, 13],
        "relocations_per_pack": 40,
        "pairs_stable": final_pairs == pairs,
        "index_files_stable": final_measure.files == population_measure.files,
        "extent_growth": final_pairs != pairs,
        "reuses_stable": first.reuses == second.reuses,
        "reuses_bounded_per_relocation": first.reuses >= 40 && second.reuses >= 40,
        "population": structural(population_work),
        "first": first.logical.clone(),
        "cold_open": structural(cold_open),
        "cold": cold_reads.logical.clone(),
        "second": second.logical.clone(),
        "warm": warm_reads.logical.clone(),
        "final": structural(final_work),
        "bounded_lookup": true,
        "scratch_files": 0,
        "cold_and_warm": true,
        "verified": true,
        "verification": verification,
        "logical_sha256": logical_sha256,
    });

    Reuse {
        detail,
        stable,
        logical,
        logical_sha256,
        phases,
    }
}
