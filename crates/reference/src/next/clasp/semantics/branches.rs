use super::super::Mode;
use super::{create, delete, normal, put, request, restore};
use crate::next::Error;
use qoredb::{Condition, Conflict, Operation, TransactionStatus};
use serde_json::{Value, json};
use std::path::Path;

pub(super) fn case_branches_history(path: &Path, mode: Mode) -> Value {
    let mut db = create(path, mode);
    let base0 = db.pin("main", None).unwrap();
    let seed_req = request("shared", vec![], vec![put("k", "main")]);
    let seed = db.transact(&base0, &seed_req).unwrap();
    assert_eq!((seed.position, seed.outcome.sequence), (1, Some(1)));
    let seed_id = seed.events[0].id;

    let early0 = db.pin("main", Some(0)).unwrap();
    let early1 = db.pin("main", Some(1)).unwrap();
    let side = db.fork("side", &early1).unwrap();
    let side_req = request("shared", vec![], vec![put("k", "side")]);
    let side_row = db.transact(&side, &side_req).unwrap();
    assert_eq!((side_row.position, side_row.outcome.sequence), (2, Some(2)));
    assert_eq!(
        (
            side_row.branch.as_str(),
            side_row.outcome.request_id.as_str()
        ),
        ("side", "shared")
    );
    assert_eq!(side_row.outcome.checked_through, 1);
    assert_eq!(side_row.events[0].predecessor, Some(seed_id));

    let main2_req = request("main/second", vec![], vec![put("k", "main2")]);
    let main2 = db.transact(&early1, &main2_req).unwrap();
    assert_eq!((main2.position, main2.outcome.sequence), (3, Some(2)));
    assert_eq!(
        (main2.branch.as_str(), main2.outcome.checked_through),
        ("main", 1)
    );
    assert_eq!(main2.events[0].predecessor, Some(seed_id));
    let main2_id = main2.events[0].id;

    let main_cur = db.pin("main", None).unwrap();
    let side_cur = db.pin("side", None).unwrap();
    assert_eq!((main_cur.sequence, side_cur.sequence), (2, 2));
    assert_eq!(
        db.get(&main_cur, "k").unwrap().unwrap().operation.payload(),
        Some("main2")
    );
    assert_eq!(
        db.get(&side_cur, "k").unwrap().unwrap().operation.payload(),
        Some("side")
    );
    assert_eq!(db.outcome("main", "shared").unwrap().unwrap(), seed);
    assert_eq!(db.outcome("side", "shared").unwrap().unwrap(), side_row);

    assert_eq!(db.transact(&base0, &seed_req).unwrap(), seed);
    assert_eq!(db.transact(&side, &side_req).unwrap(), side_row);
    assert_eq!(db.transact(&early1, &main2_req).unwrap(), main2);
    assert!(matches!(
        db.transact(
            &base0,
            &request("shared", vec![], vec![put("k", "changed")])
        ),
        Err(Error::RequestConflict)
    ));
    assert!(matches!(
        db.transact(&main_cur, &seed_req),
        Err(Error::RequestConflict)
    ));
    assert_eq!(
        db.get(&side, "k").unwrap().unwrap().operation.payload(),
        Some("main")
    );

    let del1_req = request("del/1", vec![], vec![delete("k", "d1")]);
    let del1 = db.transact(&main_cur, &del1_req).unwrap();
    assert_eq!((del1.position, del1.outcome.sequence), (4, Some(3)));
    assert_eq!(del1.outcome.checked_through, 2);
    let del1_ev = &del1.events[0];
    assert_eq!(del1_ev.predecessor, Some(main2_id));
    assert_eq!(del1_ev.prior_live, Some(main2_id));
    assert_eq!(
        del1_ev.operation,
        Operation::Delete {
            reason: "d1".into()
        }
    );

    let main3 = db.pin("main", None).unwrap();
    let del2_req = request("del/2", vec![], vec![delete("k", "d2")]);
    let del2 = db.transact(&main3, &del2_req).unwrap();
    assert_eq!((del2.position, del2.outcome.sequence), (5, Some(4)));
    assert_eq!(del2.events[0].predecessor, Some(del1_ev.id));
    assert_eq!(del2.events[0].prior_live, Some(main2_id));
    assert_eq!(del2.events[0].prior_live, del1.events[0].prior_live);

    let main4 = db.pin("main", None).unwrap();
    assert_eq!(main4.sequence, 4);
    let empty_deleted = db
        .transact(
            &main4,
            &request(
                "empty/deleted",
                vec![Condition::Empty {
                    start: "k".into(),
                    end: "l".into(),
                }],
                vec![],
            ),
        )
        .unwrap();
    assert_eq!(empty_deleted.position, 6);
    assert_eq!(empty_deleted.outcome.status, TransactionStatus::ReadOnly);
    assert_eq!(
        (
            empty_deleted.outcome.base,
            empty_deleted.outcome.checked_through
        ),
        (Some(4), 4)
    );

    let restore_req = request("restore/1", vec![], vec![restore("k", "restored")]);
    let restored = db.transact(&main4, &restore_req).unwrap();
    assert_eq!((restored.position, restored.outcome.sequence), (7, Some(5)));
    assert_eq!(restored.events[0].predecessor, Some(del2.events[0].id));
    assert_eq!(restored.events[0].prior_live, None);
    assert_eq!(
        restored.events[0].operation,
        Operation::Restore {
            payload: "restored".into()
        }
    );

    let empty_stale = db
        .transact(
            &main4,
            &request(
                "empty/after-restore",
                vec![Condition::Empty {
                    start: "k".into(),
                    end: "l".into(),
                }],
                vec![],
            ),
        )
        .unwrap();
    assert_eq!(empty_stale.position, 8);
    assert_eq!(empty_stale.outcome.status, TransactionStatus::Conflict);
    assert_eq!(
        (
            empty_stale.outcome.base,
            empty_stale.outcome.checked_through
        ),
        (Some(4), 5)
    );
    assert_eq!(
        empty_stale.outcome.conflict,
        Some(Conflict::Condition { index: 0 })
    );

    let main5 = db.pin("main", None).unwrap();
    let empty_live = db
        .transact(
            &main5,
            &request(
                "empty/live",
                vec![Condition::Empty {
                    start: "k".into(),
                    end: "l".into(),
                }],
                vec![],
            ),
        )
        .unwrap();
    assert_eq!(empty_live.position, 9);
    assert_eq!(
        empty_live.outcome.conflict,
        Some(Conflict::Condition { index: 0 })
    );
    assert_eq!(
        (empty_live.outcome.base, empty_live.outcome.checked_through),
        (Some(5), 5)
    );

    let del3_req = request("del/3", vec![], vec![delete("k", "d3")]);
    let del3 = db.transact(&main5, &del3_req).unwrap();
    assert_eq!((del3.position, del3.outcome.sequence), (10, Some(6)));
    let restore_id = restored.events[0].id;
    assert_eq!(del3.events[0].predecessor, Some(restore_id));
    assert_eq!(del3.events[0].prior_live, Some(restore_id));
    assert_eq!(db.transact(&main_cur, &del1_req).unwrap(), del1);

    let early0_read = db.get(&early0, "k").unwrap();
    let early1_read = db.get(&early1, "k").unwrap();
    let side_old_read = db.get(&side, "k").unwrap();
    let side_latest = db.pin("side", None).unwrap();
    let side_latest_read = db.get(&side_latest, "k").unwrap();
    let main_latest = db.pin("main", None).unwrap();
    let main_latest_read = db.get(&main_latest, "k").unwrap();
    assert!(early0_read.is_none());
    assert_eq!(
        early1_read.as_ref().unwrap().operation.payload(),
        Some("main")
    );
    assert_eq!(
        side_old_read.as_ref().unwrap().operation.payload(),
        Some("main")
    );
    assert_eq!(
        side_latest_read.as_ref().unwrap().operation.payload(),
        Some("side")
    );
    assert!(main_latest_read.as_ref().unwrap().operation.is_deleted());
    let page = db.range(&early1, "k", "l", None, 10).unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].operation.payload(), Some("main"));
    assert_eq!((page.next.as_ref(), page.examined), (None, 1));

    json!({
        "decisions": [
            normal(&seed),
            normal(&side_row),
            normal(&main2),
            normal(&del1),
            normal(&del2),
            normal(&empty_deleted),
            normal(&restored),
            normal(&empty_stale),
            normal(&empty_live),
            normal(&del3),
        ],
        "reads": {
            "early0": serde_json::to_value(&early0_read).unwrap(),
            "early1": serde_json::to_value(&early1_read).unwrap(),
            "side_old": serde_json::to_value(&side_old_read).unwrap(),
            "side_latest": serde_json::to_value(&side_latest_read).unwrap(),
            "main_latest": serde_json::to_value(&main_latest_read).unwrap(),
            "range": {
                "items": serde_json::to_value(&page.items).unwrap(),
                "next": page.next,
                "examined": page.examined,
            },
        }
    })
}
