use super::super::Mode;
use super::{create, normal, normal_all, put, reopen, request};
use crate::next::{Encoding, Error, PackInfo, Placement, Submission};
use qoredb::{Condition, TransactionStatus};
use serde_json::{Value, json};
use std::path::Path;

fn pack_shape(pack: &PackInfo) -> Value {
    let mut value = serde_json::to_value(pack).unwrap();
    let object = value.as_object_mut().unwrap();
    object.insert("bytes_per_copy".into(), Value::from(0u64));
    value
}

pub(super) fn case_delivery_packs_reopen(path: &Path, mode: Mode) -> Value {
    let mut db = create(path, mode);
    let start = db.subscribe("slow").unwrap();
    assert_eq!(start.after, 0);
    let base0 = db.pin("main", None).unwrap();
    let one = request(
        "pack/1",
        vec![Condition::Absent { entity: "a".into() }],
        vec![put("a", "a1")],
    );
    let two = request(
        "pack/2",
        vec![Condition::Absent { entity: "b".into() }],
        vec![put("b", "b1")],
    );
    let batch = db
        .transact_batch(&[
            Submission {
                base: base0.clone(),
                request: one.clone(),
            },
            Submission {
                base: base0.clone(),
                request: two.clone(),
            },
        ])
        .unwrap();
    assert_eq!(batch.len(), 2);
    assert_eq!((batch[0].position, batch[0].outcome.sequence), (1, Some(1)));
    assert_eq!((batch[1].position, batch[1].outcome.sequence), (2, Some(2)));
    assert_eq!(batch[1].outcome.base, Some(0));
    assert_eq!(batch[1].outcome.checked_through, 1);

    let early = db.deliver("slow", 1).unwrap();
    assert_eq!((early.items().len(), early.cursor().after), (1, 1));
    assert_eq!(early.items()[0].position, 1);

    let main2 = db.pin("main", None).unwrap();
    let third = db
        .transact(
            &main2,
            &request(
                "pack/3",
                vec![Condition::Absent { entity: "c".into() }],
                vec![put("c", "c1")],
            ),
        )
        .unwrap();
    assert_eq!((third.position, third.outcome.sequence), (3, Some(3)));
    assert_eq!(third.outcome.checked_through, 2);

    let stale_page = db.deliver("slow", 2).unwrap();
    assert_eq!(stale_page.cursor().after, 2);
    assert_eq!(
        stale_page
            .items()
            .iter()
            .map(|d| d.position)
            .collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert_eq!(db.acknowledge(&early).unwrap().after, 1);
    assert!(matches!(
        db.acknowledge(&stale_page),
        Err(Error::Invalid(_))
    ));
    assert_eq!(db.acknowledge(&early).unwrap().after, 1);
    let tail = db.deliver("slow", 5).unwrap();
    assert_eq!(tail.cursor().after, 3);
    assert_eq!(
        tail.items().iter().map(|d| d.position).collect::<Vec<_>>(),
        vec![2, 3]
    );
    assert_eq!(db.acknowledge(&tail).unwrap().after, 3);
    let quiet = db.deliver("slow", 5).unwrap();
    assert!(quiet.items().is_empty());
    assert_eq!(quiet.cursor().after, 3);

    assert_eq!(db.decision(1).unwrap(), batch[0]);
    assert_eq!(db.outcome("main", "pack/2").unwrap().unwrap(), batch[1]);
    let pack1_before = db.pack(1).unwrap();
    assert_eq!((pack1_before.first, pack1_before.decisions), (1, 2));
    assert_eq!(
        (pack1_before.placement, pack1_before.encoding),
        (Placement::Hot, Encoding::Json)
    );
    let pack1 = db.relocate(1, Placement::Online, Encoding::Framed).unwrap();
    assert_eq!((pack1.first, pack1.decisions), (1, 2));
    assert_eq!(
        (pack1.placement, pack1.encoding),
        (Placement::Online, Encoding::Framed)
    );
    assert_eq!(db.pack(2).unwrap(), pack1);
    let pack3 = db.pack(3).unwrap();
    assert_eq!((pack3.first, pack3.decisions), (3, 1));
    assert_eq!(
        (pack3.placement, pack3.encoding),
        (Placement::Hot, Encoding::Json)
    );
    assert_eq!(db.decision(1).unwrap(), batch[0]);
    assert_eq!(db.decision(2).unwrap(), batch[1]);
    assert_eq!(db.outcome("main", "pack/1").unwrap().unwrap(), batch[0]);
    assert_eq!(
        db.replay(db.beginning().unwrap(), 10).unwrap(),
        vec![batch[0].clone(), batch[1].clone(), third.clone()]
    );
    assert_eq!(db.verify_pack(1).unwrap(), pack1);
    assert_eq!(db.verify_pack(2).unwrap(), pack1);
    assert_eq!(db.verify_pack(3).unwrap(), pack3);

    let saved_batch = batch;
    let saved_third = third.clone();
    let saved_pack1 = pack1.clone();
    let saved_pack3 = pack3.clone();
    drop(db);

    let mut db = reopen(path, mode);
    assert_eq!(db.pack(1).unwrap(), saved_pack1);
    assert_eq!(db.pack(2).unwrap(), saved_pack1);
    assert_eq!(db.pack(3).unwrap(), saved_pack3);
    assert_eq!(db.verify_pack(1).unwrap(), saved_pack1);
    assert_eq!(db.verify_pack(2).unwrap(), saved_pack1);
    assert_eq!(db.verify_pack(3).unwrap(), saved_pack3);
    assert_eq!(db.decision(1).unwrap(), saved_batch[0]);
    assert_eq!(db.decision(2).unwrap(), saved_batch[1]);
    assert_eq!(db.decision(3).unwrap(), saved_third);
    assert_eq!(
        db.replay(db.beginning().unwrap(), 10).unwrap(),
        vec![
            saved_batch[0].clone(),
            saved_batch[1].clone(),
            saved_third.clone()
        ]
    );
    assert_eq!(db.transact(&base0, &one).unwrap(), saved_batch[0]);
    assert_eq!(db.subscribe("slow").unwrap().after, 3);

    let main3 = db.pin("main", None).unwrap();
    let c_id = saved_third.events[0].id;
    let post = db
        .transact(
            &main3,
            &request(
                "post/reopen",
                vec![Condition::Version {
                    entity: "c".into(),
                    version: c_id,
                }],
                vec![put("c", "c2")],
            ),
        )
        .unwrap();
    assert_eq!((post.position, post.outcome.sequence), (4, Some(4)));
    assert_eq!(post.outcome.status, TransactionStatus::Committed);
    assert_eq!(
        (post.outcome.base, post.outcome.checked_through),
        (Some(3), 3)
    );
    assert_eq!(post.events[0].predecessor, Some(c_id));
    let pack4 = db.pack(4).unwrap();
    assert_eq!(db.verify_pack(4).unwrap(), pack4);
    let late = db.deliver("slow", 10).unwrap();
    assert_eq!(late.items().len(), 1);
    assert_eq!(late.items()[0], post);
    assert_eq!(db.acknowledge(&late).unwrap().after, 4);

    json!({
        "decisions": [
            normal(&saved_batch[0]),
            normal(&saved_batch[1]),
            normal(&saved_third),
            normal(&post),
        ],
        "early": {"after": early.cursor().after, "items": normal_all(early.items())},
        "stale": {"after": stale_page.cursor().after, "items": normal_all(stale_page.items())},
        "tail": {"after": tail.cursor().after, "items": normal_all(tail.items())},
        "quiet": {"after": quiet.cursor().after, "items": normal_all(quiet.items())},
        "late": {"after": late.cursor().after, "items": normal_all(late.items())},
        "packs": [
            pack_shape(&saved_pack1),
            pack_shape(&saved_pack3),
            pack_shape(&pack4),
        ],
    })
}
