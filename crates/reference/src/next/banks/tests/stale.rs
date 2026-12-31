use super::super::*;
use crate::next::{BankWrite, Encoding, Engine, IndexLayout, Placement, crash};
use qoredb::{Mutation, Operation, TransactionRequest};
use std::path::Path;

// The first and last pack addresses are in the same leaf, but on
// different stripes. Prime the mask with a change at the far end.
fn prime(home: &Path) {
    let mut db = Engine::create_with_index(Layout::local(home), IndexLayout::Darn).unwrap();
    for i in 1..=10 {
        let pin = db.pin("main", None).unwrap();
        let request = TransactionRequest {
            request_id: format!("r{i}"),
            conditions: vec![],
            mutations: vec![Mutation {
                entity: format!("e{i}"),
                event_time: Some(i),
                operation: Operation::Put {
                    payload: format!("payload {i}"),
                },
            }],
        };
        db.transact(&pin, &request).unwrap();
    }
    db.relocate(10, Placement::Online, Encoding::Framed)
        .unwrap();
    assert_eq!(db.info().unwrap().heights[0], 1);
    assert_eq!(db.work().index_repair_pages, 0);
}

fn healthy(db: &mut Engine, last: Placement) {
    let current = db.pin("main", None).unwrap();
    assert_eq!(current.sequence, 10);
    for i in 1..=10 {
        let pack = db.verify_pack(i).unwrap();
        assert_eq!(pack.placement, if i == 10 { last } else { Placement::Hot });
        let got = db.outcome("main", &format!("r{i}")).unwrap().unwrap();
        assert_eq!(got.position, i);
        assert_eq!(
            db.get(&current, &format!("e{i}")).unwrap().unwrap(),
            got.events[0]
        );
    }
}

#[test]
fn actual_abandoned_attempt_requires_one_repair_and_no_pre_read() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("db");
    prime(&home);
    let lost = crash::measured_stage(&home, "move");
    assert_eq!(lost["index_writes"], 1);
    assert_eq!(lost["index_syncs"], 1);
    assert_eq!(lost["index_frame_bytes"], lost["index_readback_bytes"]);
    assert!(lost["index_write_bytes"].as_u64().unwrap() > 0);
    assert_eq!(lost["switches"], 0);
    println!("Darn abandoned: {lost}");
    let mut db = Engine::open(&home).unwrap();
    assert_eq!(db.work().rolled_back_switches, 1);
    healthy(&mut db, Placement::Online);
    db.relocate(10, Placement::Hot, Encoding::Json).unwrap();
    let w = db.work();
    assert_eq!(
        (w.index_writes, w.index_partial_pages, w.index_probe_reads),
        (1, 1, 0)
    );
    assert_eq!(
        (w.index_repair_pages, w.index_repair_syncs, w.index_syncs),
        (1, 1, 2)
    );
    assert_eq!(w.index_readback_bytes, 2 * w.index_frame_bytes);
    assert!(w.index_repair_bytes > 0 && w.index_repair_bytes < w.index_frame_bytes);
    assert_eq!(db.info().unwrap().revision, 12);
    println!("Darn recovery: {}", serde_json::to_string(&w).unwrap());
    drop(db);
    let mut db = Engine::open(&home).unwrap();
    healthy(&mut db, Placement::Hot);
}

#[test]
fn repeated_loss_during_repair_never_exposes_the_abandoned_pack() {
    for stage in [
        "repair-planned",
        "torn-repair",
        "repair-written",
        "repair-synced",
        "repair-checked",
        "failed-span",
        "failed-repair",
        "selected",
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("db");
        prime(&home);
        crash::interrupt_as(&home, "staged", "move");
        crash::interrupt_as(&home, stage, "move-last");
        assert!(home.join("PENDING").exists());
        let mut db = Engine::open(&home).unwrap();
        let committed = stage == "selected";
        assert_eq!(db.work().recovered_switches, u64::from(committed));
        assert_eq!(db.work().rolled_back_switches, u64::from(!committed));
        assert!(!home.join("PENDING").exists());
        healthy(
            &mut db,
            if committed {
                Placement::Hot
            } else {
                Placement::Online
            },
        );
        if !committed {
            db.relocate(10, Placement::Hot, Encoding::Json).unwrap();
            assert!(db.work().index_repair_syncs <= 1);
        }
        assert_eq!(db.info().unwrap().revision, 12);
        drop(db);
        healthy(&mut Engine::open(&home).unwrap(), Placement::Hot);
    }
}

#[test]
fn damaged_skipped_byte_is_not_accepted_as_a_valid_predecessor() {
    for policy in [BankWrite::Whole, BankWrite::Compare, BankWrite::Darn] {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("db");
        prime(&home);
        let mut db = Engine::open(&home).unwrap();
        db.set_bank_write(policy).unwrap();
        let file = existing(&db.disk.layout, 0, true).unwrap();
        // After eleven order-root versions slot 0 is live, slot 1 retired.
        let mut byte = [0];
        let at = offset(1) + 120;
        file.read_exact_at(&mut byte, at).unwrap();
        byte[0] ^= 1;
        file.write_all_at(&byte, at).unwrap();
        file.sync_all().unwrap();
        db.relocate(10, Placement::Hot, Encoding::Json).unwrap();
        assert_eq!(
            db.work().index_repair_pages,
            u64::from(policy == BankWrite::Darn)
        );
        assert_eq!(
            db.work().index_probe_reads,
            u64::from(policy == BankWrite::Compare)
        );
        if policy == BankWrite::Darn {
            assert_eq!(db.work().index_repair_bytes, 1);
        }
        healthy(&mut db, Placement::Hot);
    }
}

#[test]
fn damaged_selected_map_or_staged_fragment_is_never_a_miss() {
    for interrupted in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("db");
        prime(&home);
        if interrupted {
            crash::interrupt_as(&home, "selected", "move-last");
        }
        let file = existing(&Layout::local(&home), 0, true).unwrap();
        let at = offset(u64::from(interrupted)) + if interrupted { 120 } else { HEADER as u64 };
        let mut old = [0];
        file.read_exact_at(&mut old, at).unwrap();
        file.write_all_at(&[old[0] ^ 1], at).unwrap();
        file.sync_all().unwrap();
        assert!(Engine::open(&home).is_err());
        assert_eq!(home.join("PENDING").exists(), interrupted);
        file.write_all_at(&old, at).unwrap();
        file.sync_all().unwrap();
        let mut db = Engine::open(&home).unwrap();
        healthy(
            &mut db,
            if interrupted {
                Placement::Hot
            } else {
                Placement::Online
            },
        );
    }
}

#[test]
fn two_bad_twins_share_a_single_repair_force() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("db");
    let mut db = Engine::create_with_index(Layout::local(&home), IndexLayout::Darn).unwrap();
    let row = |i: u64| TransactionRequest {
        request_id: format!("{i:0200}"),
        conditions: vec![],
        mutations: vec![Mutation {
            entity: format!("k{i}"),
            event_time: None,
            operation: Operation::Put {
                payload: "v".into(),
            },
        }],
    };
    for i in 1..=8 {
        let pin = db.pin("main", None).unwrap();
        db.transact(&pin, &row(i)).unwrap();
    }
    // Both single-leaf roots have flipped eight times; use the interior
    // stripe of each retired image, not the count or appended suffix.
    assert_eq!(db.info().unwrap().heights, [1, 1, 1]);
    let file = existing(&db.disk.layout, 0, true).unwrap();
    for bank in [0, 2] {
        let at = offset(bank) + 600;
        let mut b = [0];
        file.read_exact_at(&mut b, at).unwrap();
        file.write_all_at(&[b[0] ^ 1], at).unwrap();
    }
    file.sync_all().unwrap();
    let before = db.work();
    let pin = db.pin("main", None).unwrap();
    db.transact(&pin, &row(9)).unwrap();
    let after = db.work();
    assert_eq!(after.index_repair_pages - before.index_repair_pages, 2);
    assert_eq!(after.index_repair_bytes - before.index_repair_bytes, 2);
    assert_eq!(after.index_syncs - before.index_syncs, 2);
    assert_eq!(after.index_repair_syncs - before.index_repair_syncs, 1);
    drop(db);
    let mut db = Engine::open(&home).unwrap();
    for i in 1..=9 {
        assert_eq!(db.verify_pack(i).unwrap().first, i);
    }
}

#[test]
fn corruption_in_a_retained_nonroot_is_not_an_absence() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("db");
    let mut db = Engine::create_with_index(Layout::local(&home), IndexLayout::Darn).unwrap();
    for i in 0..32 {
        let pin = db.pin("main", None).unwrap();
        db.transact(
            &pin,
            &TransactionRequest {
                request_id: format!("r{i:04}"),
                mutations: vec![],
                conditions: vec![qoredb::Condition::Head {}],
            },
        )
        .unwrap();
    }
    assert!(db.info().unwrap().heights[1] >= 2);
    // Pair 1 is the original request leaf. After a split its first
    // successor keeps that pair; the tip needs a different leaf.
    let file = existing(&db.disk.layout, 0, true).unwrap();
    for bank in [2, 3] {
        let at = offset(bank) + HEADER as u64;
        let mut b = [0];
        file.read_exact_at(&mut b, at).unwrap();
        file.write_all_at(&[b[0] ^ 1], at).unwrap();
    }
    file.sync_all().unwrap();
    drop(db);
    for query in ["r0000", "r0000/missing"] {
        let mut db = Engine::open(&home).unwrap();
        assert_eq!(db.decision(1).unwrap().outcome.request_id, "r0000");
        assert_eq!(db.outcome("main", "r0031").unwrap().unwrap().position, 32);
        assert!(matches!(
            db.outcome("main", query),
            Err(Error::Corrupt("index bank digest"))
        ));
        assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
    }
}
