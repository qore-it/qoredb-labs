//! One live history. Only the test oracle keeps a vector of prior decisions.
#![forbid(unsafe_code)]
#[path = "keel/boundaries.rs"]
mod boundaries;
#[path = "keel/semantics.rs"]
mod semantics;

use qoredb::{Mutation, Operation, TransactionRequest};
use qoredb_goals::canonical::sha256_hex;
use qoredb_reference::next::{
    Cursor, Decision, Encoding, Engine, Error, Pin, Placement, Submission, Work,
};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

const PLAN: &[u8] = include_bytes!("../../../docs/research/keel-protocol.md");

fn put(entity: &str, value: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(-3),
        operation: Operation::Put {
            payload: value.into(),
        },
    }
}

fn input(base: &Pin, i: u64) -> Submission {
    let mut mutations = vec![put(&format!("inventory/{i:04}"), &format!("item {i}"))];
    if i.is_multiple_of(3) {
        mutations.push(put(&format!("ledger/{i:04}"), "posted"));
    }
    Submission {
        base: base.clone(),
        request: TransactionRequest {
            request_id: format!("request/{:04}", (i * 503) % 1009),
            conditions: vec![],
            mutations,
        },
    }
}

fn files(dir: &Path) -> usize {
    fs::read_dir(dir)
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|x| x == "bin")
        })
        .count()
}

fn check_replay(db: &mut Engine, mut cursor: Cursor, expected: &[Decision]) -> u64 {
    let mut pages = 0;
    for limit in [1, 7, 2, 31].into_iter().cycle() {
        let rows = db.replay(cursor, limit).unwrap();
        if rows.is_empty() {
            break;
        }
        assert!(rows.len() <= limit);
        let index = cursor.after as usize;
        assert_eq!(&rows, &expected[index..index + rows.len()]);
        cursor.after = rows.last().unwrap().position;
        pages += 1;
        assert!(pages <= expected.len() as u64);
    }
    assert_eq!(cursor.after, expected.len() as u64);
    pages
}

fn counts(w: Work) -> Value {
    json!({"index_reads":w.index_reads,"index_writes":w.index_writes,
        "pack_reads":w.pack_reads,"pack_writes":w.pack_writes,
        "retired":w.retired_files,"switches":w.switches})
}

fn trial(root: &Path) -> Value {
    let mut db = Engine::create(root).unwrap();
    let original = db.pin("main", None).unwrap();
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
    assert_eq!(
        selected_index as u64,
        growth.index_writes - growth.retired_files
    );
    assert_eq!(files(&root.join("hot")), 257);
    assert_eq!(files(&root.join("replica")), 257);
    assert_eq!(growth.pack_writes, 514);
    // The normalized marker contains counts, not differing random UUID widths.
    let metadata = growth.index_write_bytes + growth.control_write_bytes;
    assert!(metadata > info.decisions * 175);
    println!("Keel growth: {}", serde_json::to_string(&growth).unwrap());
    drop(db);
    let mut db = Engine::open(root).unwrap();
    let cold = db.work();
    assert_eq!(cold.pack_reads, 1);
    assert!(cold.index_reads <= 3 + u64::from(info.heights[0] + info.heights[1]));
    let last = input(&original, 771);
    assert_eq!(
        db.transact(&original, &last.request).unwrap(),
        expected[770]
    );
    let hit = db.work();
    let retry_reads = hit.index_reads - cold.index_reads;
    assert_eq!((hit.pack_reads - cold.pack_reads, hit.switches), (1, 0));
    assert_eq!(retry_reads, u64::from(info.heights[0] + info.heights[1]));
    assert!(db.outcome("main", "never issued").unwrap().is_none());
    assert_eq!(db.work().pack_reads, hit.pack_reads);

    let mut moves = vec![];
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
            after.retired_files - before.retired_files,
            u64::from(info.heights[0]) + 2
        );
        assert_eq!(db.pin("main", None).unwrap(), main);
        assert_eq!(files(&root.join("index")), selected_index);
        assert_eq!(files(&root.join("online")) + files(&root.join("hot")), 257);
        assert_eq!(files(&root.join("replica")), 257);
        drop(db);
        db = Engine::open(root).unwrap();
        assert_eq!(db.verify_pack(pos).unwrap(), pack);
        assert_eq!(db.decision(pos).unwrap(), expected[(pos - 1) as usize]);
        for pin in [&early, &side] {
            assert_eq!(
                db.get(pin, "inventory/0002").unwrap().as_ref(),
                Some(&expected[1].events[0])
            );
            assert_eq!(db.get(pin, "inventory/0003").unwrap(), None);
            assert_eq!(db.feed(pin, 0, 5).unwrap(), expected[..2]);
        }
        moves.push(
            json!({"at":pos,"first":pack.first,"placement":placement,"encoding":encoding,
            "pages_written":after.index_writes-before.index_writes,
            "retired_files":after.retired_files-before.retired_files}),
        );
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
        assert_eq!(
            db.transact(&original, &r.request).unwrap(),
            expected[i as usize - 1]
        );
        let mut changed = r.request;
        changed.mutations[0].event_time = Some(501);
        assert!(matches!(
            db.transact(&original, &changed),
            Err(Error::RequestConflict)
        ));
    }
    assert_eq!(db.info().unwrap(), after);
    let pin = db.pin("main", None).unwrap();
    let next = db.transact(&pin, &input(&pin, 772).request).unwrap();
    assert_eq!(next.position, 772);
    drop(db);
    let mut db = Engine::open(root).unwrap();
    assert_eq!(db.subscribe("billing").unwrap(), advanced);
    assert_eq!(db.decision(772).unwrap(), next);
    json!({"packs":info.packs,"positions":info.decisions,"events":info.events,"heights":heights,
        "growth":counts(growth),"live_index_files":selected_index,"cold":counts(cold),
        "last_retry_index_reads":retry_reads,"last_retry_pack_reads":hit.pack_reads-cold.pack_reads,
        "replayed":expected.len()-1,"pages":pages,"old_cursor":cursor.after,"resumed":advanced.after,
        "moves":moves,"retry_checks":expected.len(),"changed_intents":expected.len(),
        "next_position":next.position,"metadata_exceeds_175_bytes_per_decision":true})
}

#[test]
fn stable_identity_across_packing_recovery_and_replacement() {
    let temp = tempfile::tempdir().unwrap();
    let marker = json!({
        "schema":"qoredb-reference/keel/v1","protocol_sha256":sha256_hex(PLAN),
        "synthetic":true,"hardware_timing":false,"qualification_evidence":false,
        "promotion":false,"deployment_authorized":false,
        "history":trial(&temp.path().join("live")),
        "batch":semantics::batch_comparison(temp.path()),
    });
    println!("\nQOREDB_KEEL {marker}");
}
