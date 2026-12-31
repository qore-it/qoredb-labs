use super::*;
use qoredb::{Condition, Conflict, Operation, TransactionStatus};

pub(super) fn batch_comparison(dir: &Path) -> Value {
    let mut singles = Engine::create(dir.join("serial")).unwrap();
    let mut packed = Engine::create(dir.join("packed")).unwrap();
    let base = singles.pin("main", None).unwrap();
    let mut rows: Vec<_> = (1..=8).map(|i| input(&base, i)).collect();
    let mut expected = vec![];
    for r in &rows {
        expected.push(singles.transact(&base, &r.request).unwrap());
    }
    let pin = packed.pin("main", None).unwrap();
    for row in &mut rows {
        row.base = pin.clone();
    }
    let got = packed.transact_batch(&rows).unwrap();
    for (actual, mut want) in got.iter().zip(expected) {
        want.outcome.store_id = pin.store_id;
        assert_eq!(
            (&actual.outcome, &actual.events),
            (&want.outcome, &want.events)
        );
    }
    let a = singles.work();
    let b = packed.work();
    assert_eq!(
        (a.switches, b.switches, a.pack_writes, b.pack_writes),
        (8, 1, 16, 2)
    );
    assert!(b.index_writes < a.index_writes);
    assert_eq!(packed.transact_batch(&rows).unwrap(), got);
    assert_eq!(packed.work().switches, 1);
    println!(
        "Keel serial: {}\nKeel packed: {}",
        serde_json::to_string(&a).unwrap(),
        serde_json::to_string(&b).unwrap()
    );
    json!({"single":counts(a),"packed":counts(b)})
}

#[test]
fn intra_group_phantoms_nonwrites_and_bad_last_member() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("db");
    let mut db = Engine::create(&root).unwrap();
    let base = db.pin("main", None).unwrap();
    let mut rows: Vec<_> = (1..=8).map(|i| input(&base, i)).collect();
    rows[0].request.mutations = vec![put("e", "e"), put("f", "f")];
    rows[1].request.conditions.push(Condition::Range {
        start: "a".into(),
        end: "g".into(),
    });
    rows[2].request.mutations.push(put("e", "wrong"));
    rows[3]
        .request
        .conditions
        .push(Condition::Absent { entity: "t".into() });
    rows[3].request.mutations.clear();
    rows[4].request.conditions.push(Condition::Head {});
    rows[5] = rows[0].clone();
    let mut ninth = rows.clone();
    ninth.push(input(&base, 9));
    assert!(matches!(db.transact_batch(&ninth), Err(Error::Limit(_))));
    let mut invalid = rows.clone();
    invalid[7].request.mutations[0].entity.clear();
    assert!(matches!(
        db.transact_batch(&invalid),
        Err(Error::Invalid(_))
    ));
    invalid[7] = rows[0].clone();
    invalid[7].request.mutations.pop();
    assert!(matches!(
        db.transact_batch(&invalid),
        Err(Error::RequestConflict)
    ));
    assert_eq!(db.info().unwrap().decisions, 0);
    assert_eq!(db.work().pack_writes, 0);
    let result = db.transact_batch(&rows).unwrap();
    assert_eq!(result[0], result[5]);
    assert_eq!(
        result[1].outcome.conflict,
        Some(Conflict::Condition { index: 0 })
    );
    assert_eq!(
        result[2].outcome.conflict,
        Some(Conflict::Write { index: 2 })
    );
    assert_eq!(result[3].outcome.status, TransactionStatus::ReadOnly);
    assert_eq!(result[4].outcome.status, TransactionStatus::Conflict);
    assert_eq!(db.info().unwrap().decisions, 7);
    let current = db.pin("main", None).unwrap();
    assert_eq!(current.sequence, 3);
    assert!(db.get(&current, "inventory/0003").unwrap().is_none());
    drop(db);
    let mut db = Engine::open(&root).unwrap();
    let before = db.info().unwrap();
    assert_eq!(db.transact_batch(&rows).unwrap(), result);
    assert_eq!(db.info().unwrap(), before);
}

#[test]
fn live_ranges_include_inheritance_but_not_tombstones_or_future_rows() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Engine::create(dir.path().join("db")).unwrap();
    let empty = db.pin("main", None).unwrap();
    let mut r = input(&empty, 1).request;
    r.mutations = ["a", "a\0", "a\0b", "b", "β"].map(|k| put(k, k)).to_vec();
    db.transact(&empty, &r).unwrap();
    let main = db.pin("main", None).unwrap();
    let side = db.fork("s\0ide", &main).unwrap();
    r.mutations = vec![
        put("x", "private"),
        put("b", "new"),
        Mutation {
            entity: "a\0".into(),
            event_time: Some(-4),
            operation: Operation::Delete {
                reason: "example".into(),
            },
        },
    ];
    db.transact(&side, &r).unwrap();
    let private = db.pin(&side.branch, None).unwrap();
    let child = db.fork("child", &private).unwrap();
    let mut later = input(&private, 2).request;
    later.mutations = vec![put("z", "invisible"), put("b", "future")];
    db.transact(&private, &later).unwrap();
    let mut after = None;
    let mut ids = vec![];
    loop {
        let page = db.range(&child, "a", "ω", after.as_deref(), 1).unwrap();
        assert!(page.examined <= 1);
        ids.extend(page.items.iter().map(|v| v.entity.clone()));
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    assert_eq!(ids, ["a", "a\0b", "b", "x", "β"]);
    assert_eq!(
        db.get(&child, "b").unwrap().unwrap().operation.payload(),
        Some("new")
    );
    assert!(
        db.get(&child, "a\0")
            .unwrap()
            .unwrap()
            .operation
            .is_deleted()
    );
    assert_eq!(db.range(&main, "a", "ω", None, 20).unwrap().items.len(), 5);
    assert!(
        db.range(&empty, "a", "ω", None, 20)
            .unwrap()
            .items
            .is_empty()
    );
    assert!(db.range(&main, "x", "a", None, 20).is_err());
}
