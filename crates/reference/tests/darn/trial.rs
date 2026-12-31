use super::support::{
    Strategy, assert_delta, assert_work, counts, create, delta, layout_name, logical_delta,
    logical_work, method_name, open, pack_stable, reconcile, reconcile_delta, structural,
};
use super::weft_support::{
    address_span, assert_clean_store, check_replay, decision_value, decisions_value, extent_count,
    files, input, measure_index, normalized, stock,
};
use qoredb_goals::canonical::sha256_hex;
use qoredb_reference::next::{BankWrite, Cursor, Encoding, Error, Placement, Work};
use serde_json::{Value, json};
use std::path::Path;

pub(super) struct Trial {
    pub detail: Value,
    pub stable: Value,
    pub logical: Value,
    pub logical_sha256: String,
    pub phases: Value,
    pub store_id: [u8; 16],
}

pub(super) fn run(root: &Path, strategy: Strategy) -> Trial {
    let mut db = create(root, strategy);
    assert_eq!(db.index_pairs(), 0);
    let original = db.pin("main", None).unwrap();
    let store_id = original.store_id.0;
    let mut expected = vec![];
    let mut heights = vec![];
    let mut old = None;
    for pack in 0..257 {
        let group: Vec<_> = (1..=3).map(|j| input(&original, 3 * pack + j)).collect();
        let result = db.transact_batch(&group).unwrap();
        for (row, item) in result.iter().zip(group) {
            assert_eq!(row.outcome.sequence, Some(row.position));
            assert_eq!(row.position, expected.len() as u64 + 1);
            assert_eq!(row.outcome.request_id, item.request.request_id);
            assert_eq!(row.events.len(), item.request.mutations.len());
            for (event, m) in row.events.iter().zip(item.request.mutations) {
                assert_eq!(
                    (event.entity.as_str(), &event.operation),
                    (m.entity.as_str(), &m.operation)
                );
            }
            expected.push(row.clone());
        }
        let info = db.info().unwrap();
        if heights.last() != Some(&info.heights) {
            heights.push(info.heights);
        }
        if pack == 0 {
            let early = db.pin("main", Some(2)).unwrap();
            let side = db.fork("fork", &early).unwrap();
            db.subscribe("billing").unwrap();
            let start = db.deliver("billing", 1).unwrap();
            let next = db.acknowledge(&start).unwrap();
            assert_eq!(next.after, 1);
            old = Some((early, side, serde_json::to_vec(&next).unwrap()));
        }
    }
    let (early, side, token) = old.unwrap();
    let pending = db.deliver("billing", 5).unwrap();
    let growth = db.work();
    let info = db.info().unwrap();
    assert_eq!(
        (info.packs, info.decisions, info.committed, info.events),
        (257, 771, 771, 1028)
    );
    assert!(info.heights.iter().all(|&h| h >= 3));
    let selected_index = files(&root.join("index"));
    let growth_measure = measure_index(root);
    let growth_pairs = db.index_pairs();
    let growth_extents = extent_count(growth_pairs);
    let growth_span = address_span(strategy.layout, growth_pairs);
    let inventory = stock(root, strategy.layout, growth_pairs, growth, growth_measure);
    assert!(growth_pairs > 0);
    assert_eq!(selected_index as u64, growth_extents);
    assert_eq!(selected_index, growth_measure.files);
    assert_eq!(files(&root.join("hot")), 257);
    assert_eq!(files(&root.join("replica")), 257);
    assert_eq!(files(&root.join("online")), 0);
    assert_eq!(growth.pack_writes, 514);
    let metadata = growth.index_write_bytes + growth.control_write_bytes;
    assert!(metadata > info.decisions * 175);
    assert_delta(
        Work::default(),
        growth,
        strategy.method == BankWrite::Compare,
    );
    if strategy.method == BankWrite::Whole {
        assert_eq!(growth.index_partial_pages, 0);
        assert_eq!(growth.index_ranges, growth.index_writes);
    } else {
        assert!(growth.index_partial_pages > 0, "no partial bank writes");
        assert!(growth.index_write_bytes < growth.index_frame_bytes);
    }
    assert_clean_store(root);

    drop(db);
    let mut db = open(root, strategy);
    assert_eq!(db.index_pairs(), growth_pairs);
    let cold = db.work();
    assert_eq!(cold.pack_reads, 1);
    assert!(cold.index_reads <= 3 + u64::from(info.heights[0] + info.heights[1]));
    assert_delta(Work::default(), cold, false);
    let last = input(&original, 771);
    assert_eq!(
        db.transact(&original, &last.request).unwrap(),
        expected[770]
    );
    let hit = db.work();
    let retry_reads = hit.index_reads - cold.index_reads;
    assert_eq!((hit.pack_reads - cold.pack_reads, hit.switches), (1, 0));
    assert_eq!(retry_reads, u64::from(info.heights[0] + info.heights[1]));
    assert_delta(cold, hit, false);

    let before_miss = db.work();
    assert!(db.outcome("main", "never issued").unwrap().is_none());
    let miss = db.work();
    let miss_index_reads = miss.index_reads - before_miss.index_reads;
    assert_eq!(miss.pack_reads - before_miss.pack_reads, 0);
    assert_eq!(miss_index_reads, u64::from(info.heights[1]));
    assert_delta(before_miss, miss, false);

    let before_first = db.work();
    assert_eq!(db.decision(1).unwrap(), expected[0]);
    let first = db.work();
    let first_index_reads = first.index_reads - before_first.index_reads;
    let first_pack_reads = first.pack_reads - before_first.pack_reads;
    assert_eq!(first_pack_reads, 1);
    assert_eq!(first_index_reads, u64::from(info.heights[0]));
    assert_delta(before_first, first, false);

    let before_last = db.work();
    assert_eq!(db.decision(771).unwrap(), expected[770]);
    let last_decision = db.work();
    let last_index_reads = last_decision.index_reads - before_last.index_reads;
    let last_pack_reads = last_decision.pack_reads - before_last.pack_reads;
    assert_eq!(last_pack_reads, 1);
    assert_eq!(last_index_reads, u64::from(info.heights[0]));
    assert_delta(before_last, last_decision, false);

    let before_outcome_first = db.work();
    assert_eq!(
        db.outcome("main", &expected[0].outcome.request_id).unwrap(),
        Some(expected[0].clone())
    );
    let outcome_first = db.work();
    let outcome_first_index_reads = outcome_first.index_reads - before_outcome_first.index_reads;
    let outcome_first_pack_reads = outcome_first.pack_reads - before_outcome_first.pack_reads;
    assert_eq!(outcome_first_pack_reads, 1);
    assert_eq!(
        outcome_first_index_reads,
        u64::from(info.heights[0] + info.heights[1])
    );
    assert_delta(before_outcome_first, outcome_first, false);

    let before_outcome_last = db.work();
    assert_eq!(
        db.outcome("main", &expected[770].outcome.request_id)
            .unwrap(),
        Some(expected[770].clone())
    );
    let outcome_last = db.work();
    let outcome_last_index_reads = outcome_last.index_reads - before_outcome_last.index_reads;
    let outcome_last_pack_reads = outcome_last.pack_reads - before_outcome_last.pack_reads;
    assert_eq!(outcome_last_pack_reads, 1);
    assert_eq!(
        outcome_last_index_reads,
        u64::from(info.heights[0] + info.heights[1])
    );
    assert_delta(before_outcome_last, outcome_last, false);

    let mut moves = vec![];
    let mut move_stable = vec![];
    let mut verification = 0u64;
    for (pos, placement, encoding) in [
        (2, Placement::Online, Encoding::Framed),
        (770, Placement::Online, Encoding::Framed),
        (1, Placement::Hot, Encoding::Json),
        (3, Placement::Online, Encoding::Framed),
    ] {
        let before = db.work();
        let main = db.pin("main", None).unwrap();
        let pack = db.relocate(pos, placement, encoding).unwrap();
        let after = db.work();
        assert_eq!(pack.first, (pos - 1) / 3 * 3 + 1);
        assert_eq!(pack.decisions, 3);
        assert_eq!(
            after.index_writes - before.index_writes,
            u64::from(info.heights[0])
        );
        assert_eq!(
            after.index_retired - before.index_retired,
            u64::from(info.heights[0])
        );
        assert_eq!(after.retired_files - before.retired_files, 2);
        assert_eq!(db.pin("main", None).unwrap(), main);
        assert_eq!(files(&root.join("index")), selected_index);
        assert_eq!(files(&root.join("online")) + files(&root.join("hot")), 257);
        assert_eq!(files(&root.join("replica")), 257);
        assert_delta(before, after, strategy.method == BankWrite::Compare);
        drop(db);
        db = open(root, strategy);
        assert_eq!(db.index_pairs(), growth_pairs);
        assert_eq!(db.verify_pack(pos).unwrap(), pack);
        verification += 1;
        assert_eq!(db.decision(pos).unwrap(), expected[(pos - 1) as usize]);
        for pin in [&early, &side] {
            assert_eq!(
                db.get(pin, "inventory/0002").unwrap().as_ref(),
                Some(&expected[1].events[0])
            );
            assert_eq!(db.get(pin, "inventory/0003").unwrap(), None);
            assert_eq!(db.feed(pin, 0, 5).unwrap(), expected[..2]);
        }
        moves.push(json!({
            "at": pos,
            "first": pack.first,
            "placement": placement,
            "encoding": encoding,
            "work": delta(before, after),
            "reconcile": reconcile_delta(before, after),
        }));
        move_stable.push(json!({
            "at": pos,
            "first": pack.first,
            "placement": placement,
            "encoding": encoding,
            "pack": pack_stable(&pack),
            "logical": logical_delta(before, after),
        }));
    }
    let cursor: Cursor = serde_json::from_slice(&token).unwrap();
    assert_eq!(db.subscribe("billing").unwrap(), cursor);
    assert_eq!(db.deliver("billing", 5).unwrap().items(), pending.items());
    let pages = check_replay(&mut db, cursor, &expected);
    let advanced = db.acknowledge(&pending).unwrap();
    assert_eq!(advanced.after, 6);
    assert_eq!(db.acknowledge(&pending).unwrap(), advanced);
    let after = db.info().unwrap();
    for i in 1..=771 {
        let r = input(&original, i);
        let before_exact = db.work();
        assert_eq!(
            db.transact(&original, &r.request).unwrap(),
            expected[i as usize - 1]
        );
        let after_exact = db.work();
        assert_delta(before_exact, after_exact, false);
        let mut changed = r.request;
        changed.mutations[0].event_time = Some(501);
        let before_changed = db.work();
        assert!(matches!(
            db.transact(&original, &changed),
            Err(Error::RequestConflict)
        ));
        let after_changed = db.work();
        assert_delta(before_changed, after_changed, false);
    }
    assert_eq!(db.info().unwrap(), after);
    let pin = db.pin("main", None).unwrap();
    let next = db.transact(&pin, &input(&pin, 772).request).unwrap();
    assert_eq!(next.position, 772);
    drop(db);
    let mut db = open(root, strategy);
    assert!(db.index_pairs() >= growth_pairs);
    assert_eq!(db.subscribe("billing").unwrap(), advanced);
    assert_eq!(db.decision(772).unwrap(), next);
    let verify_first = db.verify_pack(1).unwrap();
    let verify_last = db.verify_pack(772).unwrap();
    assert_eq!(verify_first.first, 1);
    assert_eq!(verify_last.first, 772);
    verification += 2;
    assert_eq!(db.info().unwrap().decisions, 772);
    assert_clean_store(root);
    let final_measure = measure_index(root);
    let final_pairs = db.index_pairs();
    let final_span = address_span(strategy.layout, final_pairs);
    let final_extents = extent_count(final_pairs);
    let final_work = db.work();
    assert_work(final_work);

    let logical_moves: Vec<_> = move_stable
        .iter()
        .map(|item| {
            json!({
                "at": item["at"],
                "first": item["first"],
                "placement": item["placement"],
                "encoding": item["encoding"],
                "pack": item["pack"],
                "logical": item["logical"],
            })
        })
        .collect();
    let logical = json!({
        "decisions": decisions_value(&expected),
        "heights": heights,
        "moves": logical_moves,
        "old_pins": {
            "get_0002": normalized(&expected[1].events[0]),
            "feed": decisions_value(&expected[..2]),
        },
        "delivery": {
            "pending": decisions_value(pending.items()),
            "advanced_after": advanced.after,
        },
        "replay": {
            "pages": pages,
            "cursor_after": cursor.after,
            "rows": decisions_value(&expected[cursor.after as usize..]),
        },
        "miss": {"outcome": Value::Null, "index_reads": miss_index_reads},
        "first": {"decision": decision_value(&expected[0])},
        "last": {"decision": decision_value(&expected[770])},
        "retries": {"exact": 771, "changed": 771},
        "next": decision_value(&next),
        "info": {
            "decisions": info.decisions,
            "committed": info.committed,
            "events": info.events,
            "packs": info.packs,
        },
    });
    let logical_sha256 = sha256_hex(&serde_json::to_vec(&logical).unwrap());
    let phases = json!({
        "growth": logical_work(growth),
        "cold": logical_work(cold),
        "first": {
            "index_reads": first_index_reads,
            "pack_reads": first_pack_reads,
            "outcome_index_reads": outcome_first_index_reads,
            "outcome_pack_reads": outcome_first_pack_reads,
        },
        "last": {
            "retry_index_reads": retry_reads,
            "decision_index_reads": last_index_reads,
            "decision_pack_reads": last_pack_reads,
            "outcome_index_reads": outcome_last_index_reads,
            "outcome_pack_reads": outcome_last_pack_reads,
        },
        "miss": {
            "index_reads": miss_index_reads,
            "pack_reads": miss.pack_reads - before_miss.pack_reads,
        },
        "moves": move_stable.iter().map(|item| json!({"logical": item["logical"]})).collect::<Vec<_>>(),
    });

    let detail = json!({
        "layout": layout_name(strategy.layout),
        "bank_write": method_name(strategy.method),
        "packs": info.packs,
        "positions": info.decisions,
        "events": info.events,
        "heights": heights,
        "growth": counts(growth),
        "stock":inventory,
        "weft_control":super::weft_support::logical_work(growth),
        "reconcile": reconcile(growth),
        "growth_measure": {
            "index_bin_files": growth_measure.files,
            "index_apparent_bytes": growth_measure.apparent_bytes,
            "index_allocated_bytes": growth_measure.allocated_bytes,
        },
        "pairs": final_pairs,
        "extents": final_extents,
        "growth_pairs": growth_pairs,
        "growth_extents": growth_extents,
        "growth_address_span_bytes": growth_span,
        "address_span_bytes": final_span,
        "cold": counts(cold),
        "cold_work_delta": delta(Work::default(), cold),
        "cold_reconcile": reconcile(cold),
        "hit_work_delta": delta(cold, hit),
        "first": {
            "index_reads": first_index_reads,
            "pack_reads": first_pack_reads,
            "outcome_index_reads": outcome_first_index_reads,
            "outcome_pack_reads": outcome_first_pack_reads,
            "decision_work": delta(before_first, first),
            "outcome_work": delta(before_outcome_first, outcome_first),
        },
        "last": {
            "retry_index_reads": retry_reads,
            "decision_index_reads": last_index_reads,
            "decision_pack_reads": last_pack_reads,
            "outcome_index_reads": outcome_last_index_reads,
            "outcome_pack_reads": outcome_last_pack_reads,
            "decision_work": delta(before_last, last_decision),
            "outcome_work": delta(before_outcome_last, outcome_last),
        },
        "miss": {
            "work": delta(before_miss, miss),
            "index_reads": miss_index_reads,
        },
        "moves": moves,
        "replayed": expected.len() - 1,
        "pages": pages,
        "old_cursor": cursor.after,
        "resumed": advanced.after,
        "next_position": next.position,
        "verification": {"count": verification, "verified": true},
        "final_measure": {
            "index_bin_files": final_measure.files,
            "index_apparent_bytes": final_measure.apparent_bytes,
            "index_allocated_bytes": final_measure.allocated_bytes,
        },
        "final_work": counts(final_work),
        "final_reconcile": reconcile(final_work),
        "logical_work": logical_work(growth),
        "logical_sha256": logical_sha256,
    });

    let stable = json!({
        "layout": layout_name(strategy.layout),
        "bank_write": method_name(strategy.method),
        "growth": structural(growth),
        "cold": structural(cold),
        "first_index_reads": first_index_reads,
        "last_retry_index_reads": retry_reads,
        "last_decision_index_reads": last_index_reads,
        "miss_index_reads": miss_index_reads,
        "moves": move_stable,
        "verification": {"count": verification, "verified": true},
        "replayed": expected.len() - 1,
        "pages": pages,
        "old_cursor": cursor.after,
        "resumed": advanced.after,
        "next_position": next.position,
        "retry_checks": {"exact": 771, "changed": 771},
        "logical_sha256": logical_sha256,
    });

    Trial {
        detail,
        stable,
        logical,
        logical_sha256,
        phases,
        store_id,
    }
}
