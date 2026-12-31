use super::Mode;
use crate::next::{
    Engine, Error, INDEX_BANK_BYTES, INDEX_PAIRS_PER_EXTENT, IndexLayout, Layout,
    catalog::{self, EventRef, Index},
    tree::tuck::Capture,
};
use qoredb::{
    Condition, Mutation, Operation, TransactionRequest, TransactionStatus, Version, VersionId,
};
use std::fs;
use std::os::unix::fs::FileExt;

fn create(root: &std::path::Path, mode: Mode) -> Engine {
    let mut db = Engine::create_with_index(Layout::local(root), IndexLayout::Paired).unwrap();
    db.disk.clasp = mode;
    db
}

fn put(entity: &str, payload: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: None,
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}

fn writes(id: &str, mutations: Vec<Mutation>) -> TransactionRequest {
    TransactionRequest {
        request_id: id.into(),
        conditions: vec![],
        mutations,
    }
}

fn seed(db: &mut Engine, id: &str, items: Vec<Mutation>) {
    let pin = db.pin("main", None).unwrap();
    let decision = db.transact(&pin, &writes(id, items)).unwrap();
    assert_eq!(decision.outcome.status, TransactionStatus::Committed);
}

#[test]
fn missing_old_copies_separate_a_valid_guard_from_readable_history() {
    let tmp = tempfile::tempdir().unwrap();
    let mut db = create(&tmp.path().join("copies"), Mode::Covered);
    seed(&mut db, "old", vec![put("a", "sold")]);
    seed(&mut db, "tip", vec![put("b", "open")]);
    let pos = db.run(|s| s.address(1)).unwrap();
    let current = db.pin("main", None).unwrap();
    let req = writes("replace", vec![put("a", "new")]);
    let expected = db.preview(&current, &req).unwrap();
    let before = db.info().unwrap();
    fs::remove_file(pos.primary.path(&db.disk.layout)).unwrap();
    db.disk.clasp = Mode::Wide;
    let prior = db.work().fallback_reads;
    assert_eq!(db.preview(&current, &req).unwrap(), expected);
    assert_eq!(db.work().fallback_reads, prior + 1);
    fs::remove_file(pos.replica.path(&db.disk.layout)).unwrap();
    assert!(matches!(db.preview(&current, &req), Err(Error::Corrupt(_))));
    db.disk.clasp = Mode::Covered;
    // Negative control: nothing in the selected state entry reports the loss.
    let work = db.work();
    assert_eq!(db.preview(&current, &req).unwrap(), expected);
    assert_eq!(db.work().pack_reads, work.pack_reads);
    assert_eq!(db.info().unwrap(), before);
    assert!(matches!(db.get(&current, "a"), Err(Error::Corrupt(_))));
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
}

#[test]
fn unmarked_history_requires_the_old_lookup() {
    let tmp = tempfile::tempdir().unwrap();
    let mut db = create(&tmp.path().join("old"), Mode::Original);
    seed(&mut db, "a", vec![put("item", "prior")]);
    db.disk.clasp = Mode::Covered;
    let before = db.work().pack_reads;
    seed(&mut db, "b", vec![put("item", "second")]);
    assert_eq!(db.work().pack_reads, before + 1);
    seed(&mut db, "c", vec![put("item", "third")]);
    assert_eq!(db.work().pack_reads, before + 1);
    let del = Mutation {
        entity: "item".into(),
        event_time: None,
        operation: Operation::Delete {
            reason: "gone".into(),
        },
    };
    seed(&mut db, "d", vec![del.clone()]);
    seed(&mut db, "e", vec![del]);
    assert_eq!(db.work().pack_reads, before + 2);
    let last = db.decision(5).unwrap();
    assert_eq!(
        last.events[0].prior_live,
        Some(VersionId {
            transaction: 3,
            ordinal: 0
        })
    );
}

#[test]
fn altered_selected_state_is_not_a_miss() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("state");
    let mut db = create(&root, Mode::Covered);
    seed(&mut db, "first", vec![put("sku", "x")]);
    let pin = db.pin("main", None).unwrap();
    db.disk.capture = Some(Capture::default());
    db.get(&pin, "sku").unwrap().unwrap();
    let selected = db.disk.capture.take().unwrap().reads[0].id;
    let width = 2 * INDEX_PAIRS_PER_EXTENT;
    let file = root
        .join("index")
        .join(format!("extent-{:016x}.bin", selected / width));
    let f = fs::OpenOptions::new().write(true).open(file).unwrap();
    f.write_all_at(&[0xff], selected % width * INDEX_BANK_BYTES + 16)
        .unwrap();
    f.sync_all().unwrap();
    let req = writes("next", vec![put("sku", "y")]);
    assert!(matches!(db.preview(&pin, &req), Err(Error::Corrupt(_))));
    assert!(matches!(db.get(&pin, "sku"), Err(Error::Corrupt(_))));
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
}

#[test]
fn a_checked_path_does_not_prove_correct_stamp_construction() {
    let tmp = tempfile::tempdir().unwrap();
    let mut db = create(&tmp.path().join("stamp"), Mode::Covered);
    seed(&mut db, "first", vec![put("a", "x")]);
    let pin = db.pin("main", None).unwrap();
    let req = writes("second", vec![put("a", "y")]);
    let key = catalog::event("main", "a", 1);
    let actual = db.get(&pin, "a").unwrap().unwrap();
    let charge = super::stamp(Mode::Wide, &actual).unwrap().unwrap();
    // Correctly framed, plausible size, wrong by one byte.
    let wrong = EventRef {
        position: 1,
        ordinal: 0,
        live_bytes: Some(charge - 1),
    };
    db.run(|s| s.apply(Index::State, &[(key, serde_json::to_vec(&wrong)?)].into()))
        .unwrap();
    assert_eq!(
        db.preview(&pin, &req).unwrap().outcome.status,
        TransactionStatus::Committed
    );
    assert!(matches!(
        db.verify_pack(1),
        Err(Error::Corrupt("guard stamp mismatch"))
    ));
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
}

#[test]
fn exact_byte_ledger_and_one_byte_over() {
    let tmp = tempfile::tempdir().unwrap();
    let mut db = create(&tmp.path().join("charge"), Mode::Covered);
    let items = ["a", "b"]
        .into_iter()
        .enumerate()
        .map(|(i, name)| {
            let v = Version {
                id: VersionId {
                    transaction: 1,
                    ordinal: i as u16,
                },
                entity: name.into(),
                event_time: None,
                predecessor: None,
                prior_live: None,
                operation: Operation::Put {
                    payload: String::new(),
                },
            };
            let len = (1 << 18) + i - serde_json::to_vec(&v).unwrap().len();
            put(name, &"x".repeat(len))
        })
        .collect();
    seed(&mut db, "large", items);
    let pin = db.pin("main", None).unwrap();
    let mut req = TransactionRequest {
        request_id: "read".into(),
        mutations: vec![],
        conditions: vec![Condition::Unchanged { entity: "a".into() }; 256],
    };
    for mode in [Mode::Wide, Mode::Covered] {
        db.disk.clasp = mode;
        req.conditions[255] = Condition::Unchanged { entity: "a".into() };
        assert_eq!(
            db.preview(&pin, &req).unwrap().outcome.status,
            TransactionStatus::ReadOnly
        );
        req.conditions[255] = Condition::Unchanged { entity: "b".into() };
        assert!(matches!(
            db.preview(&pin, &req),
            Err(Error::Limit("guard validation exceeds 64 MiB"))
        ));
    }
}

#[test]
fn range_budget_counts_repeated_candidates() {
    let tmp = tempfile::tempdir().unwrap();
    let mut db = create(&tmp.path().join("range"), Mode::Wide);
    seed(
        &mut db,
        "seed",
        ["a", "b", "c", "d", "e"]
            .iter()
            .map(|k| put(k, "x"))
            .collect(),
    );
    let pin = db.pin("main", None).unwrap();
    let range = |end: &str| Condition::Range {
        start: "a".into(),
        end: end.into(),
    };
    let mut req = TransactionRequest {
        request_id: "scan".into(),
        mutations: vec![],
        conditions: vec![range("e"); 256],
    };
    for mode in [Mode::Wide, Mode::Covered] {
        db.disk.clasp = mode;
        req.conditions[255] = range("e");
        assert_eq!(
            db.preview(&pin, &req).unwrap().outcome.status,
            TransactionStatus::ReadOnly
        );
        req.conditions[255] = range("f");
        assert!(matches!(
            db.preview(&pin, &req),
            Err(Error::Limit("range validation exceeds 1024 keys"))
        ));
    }
}
