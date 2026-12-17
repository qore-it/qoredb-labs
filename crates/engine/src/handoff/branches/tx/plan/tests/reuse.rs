use super::*;

#[test]
fn a_foreign_survey_is_not_authority_at_an_equal_position() {
    let (_a, mut a) = open();
    let (_b, mut b) = open();
    let view = a.view(0, 0, None).unwrap();
    let tx = attempt(17, &view, vec![], vec![put_doc(2, 10, "private")], vec![]);
    let (proof, _) = a.survey(vec![tx.clone()]).unwrap();
    assert_eq!(
        b.recheck(Recheck::Delta, vec![tx], Some(proof)).err(),
        Some(Error::Stale)
    );
}

#[test]
fn temporal_corrections_permutations_and_tombstones_match_the_full_planner() {
    for mode in [Recheck::Delta, Recheck::Probe] {
        let (_dir, mut db) = open();
        let base = seed(&mut db, 1, vec![put_doc(6, 10, "first")]);
        let selects = [
            Select::Latest,
            Select::Effective(8),
            Select::Effective(10),
            Select::Effective(30),
        ];
        let mut window: Vec<_> = selects
            .iter()
            .enumerate()
            .map(|(i, &select)| {
                let w = witness(6, select, seen(&mut db, &base, 6, select));
                attempt(
                    100 + i as u64,
                    &base,
                    vec![w],
                    vec![put_doc(20 + i as u8, 10, "conditional")],
                    vec![],
                )
            })
            .collect();
        window.push(attempt(
            200,
            &base,
            vec![],
            vec![put_doc(20, 5, "unique")],
            vec![20],
        ));
        window.push(attempt(
            201,
            &base,
            vec![],
            vec![put_doc(6, 0, "unique")],
            vec![6],
        ));
        let (mut early, _) = db.survey(window.clone()).unwrap();
        for (i, edit) in [
            put_doc(6, 7, "older"),
            put_doc(6, 10, "tie"),
            tombstone(6, 40),
        ]
        .into_iter()
        .enumerate()
        {
            let request = Request {
                id: 2 + i as u64,
                base: db.view(0, 0, None).unwrap(),
                action: Action::Update(vec![put_doc(9, 1, "unrelated"), edit]),
            };
            db.commit(0, &request).unwrap();
            early = early
                .advance(std::iter::once(&request), db.publisher.pin())
                .unwrap();
        }
        window.rotate_right(1);
        let expected = db.plan_window(&window).unwrap();
        let (got, _, stats) = db.recheck(mode, window, Some(early)).unwrap();
        assert_eq!(got, expected);
        assert_eq!(
            verdicts(&got),
            [
                Verdict::Exists,
                Verdict::Conflict,
                Verdict::Conflict,
                Verdict::Conflict,
                Verdict::Conflict,
                Verdict::Committed
            ]
        );
        assert_eq!(
            (stats.positions, stats.writes, stats.touched, stats.changed),
            (3, 6, 4, 4)
        );
        assert_eq!(stats.rereads, if mode == Recheck::Delta { 0 } else { 4 });
    }
}

#[test]
fn a_gap_cannot_be_filled_with_an_old_observation() {
    let (_dir, mut db) = open();
    let base = db.view(0, 0, None).unwrap();
    let target = attempt(
        9,
        &base,
        vec![witness(1, Select::Latest, None)],
        vec![],
        vec![],
    );
    let (early, _) = db.survey(vec![target]).unwrap();
    seed(&mut db, 1, vec![put_doc(1, 8, "unreported")]);
    let last = Request {
        id: 2,
        base: db.view(0, 0, None).unwrap(),
        action: Action::Update(vec![put_doc(9, 1, "seen")]),
    };
    db.commit(0, &last).unwrap();
    assert!(
        early
            .advance(std::iter::once(&last), db.publisher.pin())
            .is_none()
    );
}

#[test]
fn a_permit_is_bound_to_the_full_order_and_one_parent() {
    let (_dir, mut db) = store_with(Db::new_replica);
    let base = db.view(0, 0, None).unwrap();
    let a = attempt(1, &base, vec![], vec![put_doc(1, 2, "a")], vec![]);
    let b = attempt(2, &base, vec![], vec![put_doc(2, 2, "b")], vec![]);
    db.buffer_publications().unwrap();
    let issue = |db: &mut Db| {
        db.recheck(Recheck::Full, vec![a.clone(), b.clone()], None)
            .unwrap()
            .1
    };
    let ra = a.request(Verdict::Committed);
    let rb = b.request(Verdict::Committed);
    for invalid in [
        vec![(0, &rb, "b"), (0, &ra, "a")],
        vec![(0, &ra, "a")],
        vec![(1, &ra, "a"), (0, &rb, "b")],
    ] {
        let permit = issue(&mut db);
        assert_eq!(
            db.draft_with(&invalid, Some(permit)).err(),
            Some(Error::Mismatch)
        );
        assert_eq!(db.pending(), 0);
        assert_eq!(db.view(0, 0, None).unwrap(), base);
    }
    let permit = issue(&mut db);
    let valid = [(0, &ra, "a"), (0, &rb, "b")];
    let other = issue(&mut db);
    let (draft, receipts) = db.draft_with(&valid, Some(permit)).unwrap();
    assert_eq!(receipts.len(), 2);
    assert_eq!(db.pending(), 0);
    db.activate(draft).unwrap();
    assert_eq!(db.pending(), 2);
    assert_eq!(other.apply(&mut db, &valid).err(), Some(Error::Stale));
}
