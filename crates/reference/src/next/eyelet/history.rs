use super::{Mode, create};
use crate::next::{Decision, Encoding, Engine, Error, PackInfo, Pin, Placement, Submission};
use qoredb::{
    Condition, Mutation, Operation, StoreId, TransactionRequest, TransactionStatus, Version,
};
use serde_json::Value;
use std::path::Path;

fn put(entity: &str, payload: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(7),
        operation: Operation::Put {
            payload: payload.into(),
        },
    }
}

fn request(id: &str, conditions: Vec<Condition>, mutations: Vec<Mutation>) -> TransactionRequest {
    TransactionRequest {
        request_id: id.into(),
        conditions,
        mutations,
    }
}

fn submission(base: &Pin, request: TransactionRequest) -> Submission {
    Submission {
        base: base.clone(),
        request,
    }
}

fn normal(decision: &Decision) -> Value {
    let mut row = decision.clone();
    row.outcome.store_id = StoreId([0; 16]);
    row.intent.clear();
    serde_json::to_value(row).unwrap()
}

fn expect_move(
    db: &mut Engine,
    position: u64,
    placement: Placement,
    encoding: Encoding,
) -> PackInfo {
    let before = db.pack(position).unwrap();
    let moved = db.relocate(position, placement, encoding).unwrap();
    assert_eq!(
        (moved.first, moved.decisions),
        (before.first, before.decisions)
    );
    assert_eq!((moved.placement, moved.encoding), (placement, encoding));
    assert_ne!(
        (moved.placement, moved.encoding),
        (before.placement, before.encoding)
    );
    for pos in moved.first..moved.first + u64::from(moved.decisions) {
        assert_eq!(db.pack(pos).unwrap(), moved);
    }
    assert_eq!(db.verify_pack(position).unwrap(), moved);
    moved
}

fn expect_retries(
    db: &mut Engine,
    base0: &Pin,
    seed_req: &TransactionRequest,
    seed: &Decision,
    side: &Pin,
    side_req: &TransactionRequest,
    side_row: &Decision,
) {
    let head = db.info().unwrap();
    assert_eq!(&db.transact(base0, seed_req).unwrap(), seed);
    assert_eq!(db.info().unwrap(), head);
    let changed = TransactionRequest {
        request_id: seed_req.request_id.clone(),
        conditions: seed_req.conditions.clone(),
        mutations: vec![put("acct", "changed")],
    };
    assert!(matches!(
        db.transact(base0, &changed),
        Err(Error::RequestConflict)
    ));
    assert_eq!(db.info().unwrap(), head);
    let current = db.pin("main", None).unwrap();
    assert!(matches!(
        db.transact(&current, seed_req),
        Err(Error::RequestConflict)
    ));
    assert_eq!(db.info().unwrap(), head);
    assert_eq!(&db.transact(side, side_req).unwrap(), side_row);
    assert_eq!(db.info().unwrap(), head);
}

fn expect_ninth_refusal(db: &mut Engine, tip: &Pin) {
    let before = db.info().unwrap();
    let group: Vec<Submission> = (0..9)
        .map(|i| {
            submission(
                tip,
                request(
                    &format!("ninth/{i}"),
                    vec![],
                    vec![put(&format!("ninth/k{i}"), "v")],
                ),
            )
        })
        .collect();
    assert!(matches!(db.transact_batch(&group), Err(Error::Limit(_))));
    assert_eq!(db.info().unwrap(), before);
    assert!(db.outcome("main", "ninth/0").unwrap().is_none());
    assert!(db.get(tip, "ninth/k0").unwrap().is_none());
}

fn verify_history(
    db: &mut Engine,
    decisions: &[Decision],
    packs: &[PackInfo],
    reads: &[(Pin, String, Option<Version>)],
) {
    for (i, expected) in decisions.iter().enumerate() {
        let pos = i as u64 + 1;
        assert_eq!(&db.decision(pos).unwrap(), expected);
        assert_eq!(db.pack(pos).unwrap(), packs[i]);
        assert_eq!(db.verify_pack(pos).unwrap(), packs[i]);
    }
    assert_eq!(
        db.replay(db.beginning().unwrap(), decisions.len())
            .unwrap()
            .as_slice(),
        decisions
    );
    for (pin, entity, expected) in reads {
        assert_eq!(&db.get(pin, entity).unwrap(), expected);
    }
}

fn case(path: &Path, mode: Mode) -> Value {
    let mut db = create(path, mode).unwrap();
    let base0 = db.pin("main", None).unwrap();
    let seed_req = request(
        "seed/1",
        vec![Condition::Absent {
            entity: "acct".into(),
        }],
        vec![put("acct", "seed")],
    );
    let seed = db.transact(&base0, &seed_req).unwrap();
    assert_eq!((seed.position, seed.outcome.sequence), (1, Some(1)));
    assert_eq!(seed.outcome.status, TransactionStatus::Committed);
    let mut saved = vec![seed.clone()];
    let pin0 = db.pin("main", Some(0)).unwrap();
    let pin1 = db.pin("main", Some(1)).unwrap();
    let side = db.fork("side", &pin1).unwrap();

    let base1 = db.pin("main", None).unwrap();
    let w2 = db
        .transact_batch(&[
            submission(&base1, request("w2/read", vec![Condition::Head {}], vec![])),
            submission(
                &base1,
                request("w2/write", vec![], vec![put("acct", "two")]),
            ),
        ])
        .unwrap();
    assert_eq!(w2.len(), 2);
    assert_eq!(w2[0].position, 2);
    assert_eq!(w2[0].outcome.status, TransactionStatus::ReadOnly);
    assert_eq!((w2[1].position, w2[1].outcome.sequence), (3, Some(2)));
    assert_eq!(w2[1].outcome.status, TransactionStatus::Committed);
    saved.extend(w2);

    let base2 = db.pin("main", None).unwrap();
    let large = format!("w3-{}", "x".repeat(321));
    let side_req = request("side/acct", vec![], vec![put("acct", "side")]);
    let w3 = db
        .transact_batch(&[
            submission(
                &base2,
                request("w3/main", vec![], vec![put("acct", &large)]),
            ),
            submission(&side, side_req.clone()),
            submission(
                &base1,
                request(
                    "w3/conflict",
                    vec![Condition::Head {}],
                    vec![put("never", "nope")],
                ),
            ),
        ])
        .unwrap();
    assert_eq!(w3.len(), 3);
    assert_eq!((w3[0].position, w3[0].outcome.sequence), (4, Some(3)));
    assert_eq!(w3[0].outcome.status, TransactionStatus::Committed);
    assert_eq!((w3[1].position, w3[1].outcome.sequence), (5, Some(2)));
    assert_eq!(w3[1].branch, "side");
    assert_eq!(w3[1].outcome.status, TransactionStatus::Committed);
    assert_eq!(w3[2].position, 6);
    assert_eq!(w3[2].outcome.status, TransactionStatus::Conflict);
    assert!(w3[2].outcome.sequence.is_none() && w3[2].events.is_empty());
    let side_row = w3[1].clone();
    saved.extend(w3);

    let base3 = db.pin("main", None).unwrap();
    let group: Vec<_> = [0usize, 1, 16, 257]
        .into_iter()
        .enumerate()
        .map(|(i, size)| {
            submission(
                &base3,
                request(
                    &format!("w4/{i}"),
                    vec![],
                    vec![put(&format!("w4/k{i}"), &"a".repeat(size))],
                ),
            )
        })
        .collect();
    let w4 = db.transact_batch(&group).unwrap();
    assert_eq!(w4.len(), 4);
    for (i, row) in w4.iter().enumerate() {
        assert_eq!(
            (row.position, row.outcome.sequence),
            (7 + i as u64, Some(4 + i as u64))
        );
        assert_eq!(row.outcome.status, TransactionStatus::Committed);
    }
    saved.extend(w4);

    let base7 = db.pin("main", None).unwrap();
    let mut group = vec![submission(
        &base7,
        request("w5/read", vec![Condition::Head {}], vec![]),
    )];
    for (i, size) in [2usize, 31, 129, 1025].into_iter().enumerate() {
        group.push(submission(
            &base7,
            request(
                &format!("w5/w{i}"),
                vec![],
                vec![put(&format!("w5/k{i}"), &"b".repeat(size))],
            ),
        ));
    }
    let w5 = db.transact_batch(&group).unwrap();
    assert_eq!(w5.len(), 5);
    assert_eq!(w5[0].position, 11);
    assert_eq!(w5[0].outcome.status, TransactionStatus::ReadOnly);
    for (i, row) in w5.iter().enumerate().skip(1) {
        assert_eq!(
            (row.position, row.outcome.sequence),
            (11 + i as u64, Some(7 + i as u64))
        );
        assert_eq!(row.outcome.status, TransactionStatus::Committed);
    }
    saved.extend(w5);

    let base11 = db.pin("main", None).unwrap();
    let group: Vec<_> = [3usize, 19, 67, 255, 513, 2047]
        .into_iter()
        .enumerate()
        .map(|(i, size)| {
            submission(
                &base11,
                request(
                    &format!("w6/{i}"),
                    vec![],
                    vec![put(&format!("w6/k{i}"), &"c".repeat(size))],
                ),
            )
        })
        .collect();
    let w6 = db.transact_batch(&group).unwrap();
    assert_eq!(w6.len(), 6);
    for (i, row) in w6.iter().enumerate() {
        assert_eq!(
            (row.position, row.outcome.sequence),
            (16 + i as u64, Some(12 + i as u64))
        );
    }
    saved.extend(w6);

    let base17 = db.pin("main", None).unwrap();
    let group: Vec<_> = [4usize, 11, 45, 90, 301, 900, 3003]
        .into_iter()
        .enumerate()
        .map(|(i, size)| {
            submission(
                &base17,
                request(
                    &format!("w7/{i}"),
                    vec![],
                    vec![put(&format!("w7/k{i}"), &"d".repeat(size))],
                ),
            )
        })
        .collect();
    let w7 = db.transact_batch(&group).unwrap();
    assert_eq!(w7.len(), 7);
    for (i, row) in w7.iter().enumerate() {
        assert_eq!(
            (row.position, row.outcome.sequence),
            (22 + i as u64, Some(18 + i as u64))
        );
    }
    saved.extend(w7);

    let base24 = db.pin("main", None).unwrap();
    let group: Vec<_> = [0usize, 1, 7, 63, 127, 511, 1023, 4095]
        .into_iter()
        .enumerate()
        .map(|(i, size)| {
            submission(
                &base24,
                request(
                    &format!("w8/{i}"),
                    vec![],
                    vec![put(&format!("w8/k{i}"), &"e".repeat(size))],
                ),
            )
        })
        .collect();
    let w8 = db.transact_batch(&group).unwrap();
    assert_eq!(w8.len(), 8);
    for (i, row) in w8.iter().enumerate() {
        assert_eq!(
            (row.position, row.outcome.sequence),
            (29 + i as u64, Some(25 + i as u64))
        );
    }
    saved.extend(w8);
    assert_eq!(saved.len(), 36);
    assert_eq!(db.info().unwrap().decisions, 36);

    let starts = [1u64, 2, 4, 7, 11, 16, 22, 29];
    for (i, start) in starts.into_iter().enumerate() {
        let info = db.pack(start).unwrap();
        assert_eq!(info.first, start);
        assert_eq!(info.decisions, (i + 1) as u8);
        assert_eq!(
            (info.placement, info.encoding),
            (Placement::Hot, Encoding::Json)
        );
        for pos in info.first..info.first + u64::from(info.decisions) {
            assert_eq!(db.pack(pos).unwrap(), info);
        }
    }

    expect_retries(
        &mut db, &base0, &seed_req, &seed, &side, &side_req, &side_row,
    );
    let main_tip = db.pin("main", None).unwrap();
    expect_ninth_refusal(&mut db, &main_tip);

    let old_cursor = db.beginning().unwrap();
    assert_eq!(db.subscribe("slow").unwrap().after, 0);
    let unacked = db.deliver("slow", 34).unwrap();
    assert_eq!(unacked.cursor().after, 34);
    assert_eq!(unacked.items(), &saved[..34]);
    let mid = db.deliver("slow", 31).unwrap();
    assert_eq!(mid.cursor().after, 31);
    assert_eq!(mid.items(), &saved[..31]);
    let acked = db.acknowledge(&mid).unwrap();
    assert_eq!(acked.after, 31);
    let mid_pack = db.pack(acked.after).unwrap();
    assert_eq!((mid_pack.first, mid_pack.decisions), (29, 8));
    assert_eq!(db.subscribe("slow").unwrap().after, 31);

    expect_move(&mut db, 1, Placement::Online, Encoding::Framed);
    expect_move(&mut db, 2, Placement::Online, Encoding::Json);
    expect_move(&mut db, 4, Placement::Hot, Encoding::Framed);
    expect_move(&mut db, 7, Placement::Online, Encoding::Framed);
    expect_move(&mut db, 11, Placement::Hot, Encoding::Framed);
    expect_move(&mut db, 16, Placement::Online, Encoding::Json);
    for (placement, encoding) in [
        (Placement::Online, Encoding::Framed),
        (Placement::Hot, Encoding::Json),
        (Placement::Online, Encoding::Framed),
        (Placement::Hot, Encoding::Json),
    ] {
        expect_move(&mut db, 29, placement, encoding);
    }

    let pins = {
        let pin2 = db.pin("main", Some(2)).unwrap();
        let pin3 = db.pin("main", Some(3)).unwrap();
        let side_early = side.clone();
        let side_tip = db.pin("side", None).unwrap();
        let main_tip = db.pin("main", None).unwrap();
        vec![
            (pin0, "acct".into(), None),
            (pin1, "acct".into(), Some(saved[0].events[0].clone())),
            (pin2, "acct".into(), Some(saved[2].events[0].clone())),
            (pin3, "acct".into(), Some(saved[3].events[0].clone())),
            (side_early, "acct".into(), Some(saved[0].events[0].clone())),
            (side_tip, "acct".into(), Some(saved[4].events[0].clone())),
            (
                main_tip.clone(),
                "acct".into(),
                Some(saved[3].events[0].clone()),
            ),
            (main_tip.clone(), "never".into(), None),
            (
                main_tip.clone(),
                "w4/k3".into(),
                Some(saved[9].events[0].clone()),
            ),
            (
                main_tip.clone(),
                "w6/k0".into(),
                Some(saved[15].events[0].clone()),
            ),
            (main_tip, "w8/k7".into(), Some(saved[35].events[0].clone())),
        ]
    };
    let mut packs = Vec::new();
    for pos in 1..=saved.len() as u64 {
        packs.push(db.pack(pos).unwrap());
    }
    verify_history(&mut db, &saved, &packs, &pins);
    assert_eq!(
        db.replay(old_cursor, saved.len()).unwrap().as_slice(),
        saved.as_slice()
    );
    assert_eq!(unacked.items(), &saved[..34]);

    drop(db);
    let mut db = Engine::open(path).unwrap();
    expect_retries(
        &mut db, &base0, &seed_req, &seed, &side, &side_req, &side_row,
    );
    verify_history(&mut db, &saved, &packs, &pins);
    assert_eq!(
        db.replay(old_cursor, saved.len()).unwrap().as_slice(),
        saved.as_slice()
    );
    assert_eq!(db.pack(31).unwrap(), packs[30]);
    assert_eq!(db.subscribe("slow").unwrap().after, 31);
    assert_eq!(unacked.items(), &saved[..34]);
    assert!(matches!(db.acknowledge(&unacked), Err(Error::Invalid(_))));
    assert_eq!(db.info().unwrap().decisions, 36);
    let tail = db.deliver("slow", 10).unwrap();
    assert_eq!(tail.cursor().after, 36);
    assert_eq!(tail.items(), &saved[31..]);
    assert_eq!(db.acknowledge(&tail).unwrap().after, 36);
    let quiet = db.deliver("slow", 10).unwrap();
    assert!(quiet.items().is_empty());
    assert_eq!(quiet.cursor().after, 36);

    Value::Array(saved.iter().map(normal).collect())
}

#[test]
fn history_relocation_and_consumer_match_across_eyelet_modes() {
    let dir = tempfile::tempdir().unwrap();
    let mut expected = None;
    for (i, mode) in [Mode::Original, Mode::Compact, Mode::Wide, Mode::Direct]
        .into_iter()
        .enumerate()
    {
        let got = case(&dir.path().join(format!("eyelet-{i}")), mode);
        match &expected {
            Some(expected) => assert_eq!(&got, expected, "Eyelet diverged under {mode:?}"),
            None => expected = Some(got),
        }
    }
}
