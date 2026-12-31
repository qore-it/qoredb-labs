use super::{create, put, request};
use qoredb::{Condition, TransactionStatus};
use qoredb_reference::next::{BankWrite, Engine, Error, IndexLayout};

#[test]
fn darn_policy_changes_and_extent_rollover_match_expected_state() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("db");
    let mut db = create(&root, IndexLayout::Darn);
    let policies = [BankWrite::Whole, BankWrite::Compare, BankWrite::Darn];
    let mut last = None;

    const WRITES: u64 = 320;
    for i in 0..WRITES {
        let policy = policies[(i as usize / 3) % policies.len()];
        db.set_bank_write(policy).unwrap();
        assert_eq!(db.bank_write(), policy);
        let base = db.pin("main", None).unwrap();
        let entity = format!("roll/{i:04}");
        let payload = format!("payload-{i}");
        let req = request(
            &format!("roll/{i:04}"),
            vec![Condition::Absent {
                entity: entity.clone(),
            }],
            vec![put(&entity, &payload, i as i64)],
        );
        let decision = db.transact(&base, &req).unwrap();
        assert_eq!(decision.outcome.status, TransactionStatus::Committed);
        assert_eq!(decision.outcome.sequence, Some(i + 1));
        last = Some((base, req, decision));

        if i % 40 == 39 {
            drop(db);
            db = Engine::open(&root).unwrap();
            assert_eq!(db.index_layout(), IndexLayout::Darn);
            assert_eq!(db.bank_write(), BankWrite::Darn);
            let head = db.pin("main", None).unwrap();
            assert_eq!(head.sequence, i + 1);
            let got = db.get(&head, &entity).unwrap().unwrap();
            assert_eq!(got.operation.payload(), Some(payload.as_str()));
        }
    }

    assert!(db.index_pairs() > qoredb_reference::next::INDEX_PAIRS_PER_EXTENT);
    let pairs = db.index_pairs();
    let (base, req, decision) = last.unwrap();
    drop(db);
    let mut db = Engine::open(&root).unwrap();
    assert_eq!(db.bank_write(), BankWrite::Darn);
    assert_eq!(db.index_pairs(), pairs);
    assert_eq!(db.transact(&base, &req).unwrap(), decision);
    let mut changed = req.clone();
    changed.mutations[0].event_time = Some(-1);
    assert!(matches!(
        db.transact(&base, &changed),
        Err(Error::RequestConflict)
    ));
    let head = db.pin("main", None).unwrap();
    assert_eq!(head.sequence, WRITES);
    let mut names = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let page = db
            .range(&head, "roll/", "roll0", after.as_deref(), 17)
            .unwrap();
        names.extend(page.items.iter().map(|item| item.entity.clone()));
        match page.next {
            Some(key) => after = Some(key),
            None => break,
        }
    }
    assert_eq!(
        names,
        (0..WRITES)
            .map(|i| format!("roll/{i:04}"))
            .collect::<Vec<_>>()
    );
    let first = db.get(&head, "roll/0000").unwrap().unwrap();
    assert_eq!(first.operation.payload(), Some("payload-0"));
}
