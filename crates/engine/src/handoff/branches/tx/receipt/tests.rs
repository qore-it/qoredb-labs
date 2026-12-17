mod support;

use super::*;
use support::*;

#[test]
fn a_certified_commit_indexes_its_writes_and_records_the_outcome() {
    let (_dir, mut db) = replica();
    let request = input(&mut db, 0, 1, vec![write(1, "red")]);
    let stated = planned(&mut db, &request);
    assert_eq!(stated, Verdict::Committed, "a blind put commits");
    let receipt = apply(&mut db, &request, stated, "tag-1").unwrap();
    assert_eq!(receipt.store_id, db.applied().0.domain);
    assert_eq!((receipt.sequence, receipt.events), (1, 1));
    assert_eq!(db.applied().0.through, 1);
    assert_eq!(db.installed().unwrap().as_deref(), Some("tag-1"));
    let event = db.event(1).unwrap();
    assert!(matches!(event.marker.kind, Kind::Update));
    assert_eq!(event.marker.prior, 0);
    assert_eq!(event.documents.len(), 1);
    let view = db.view(0, 0, None).unwrap();
    let point = db.point(0, &view, 1, Select::Latest).unwrap();
    assert_eq!(point.document.unwrap().edit, Edit::Put("red".into()));
    assert_eq!(
        db.retry_decision(&request).unwrap(),
        Some(Decision {
            receipt,
            verdict: stated
        })
    );
    assert_eq!(db.applied().0.through, 1, "a retry adds nothing");
}

#[test]
fn a_control_decision_records_a_marker_and_no_versions() {
    let (_dir, mut db) = replica();
    let request = input(&mut db, 0, 2, vec![]);
    let stated = planned(&mut db, &request);
    assert_ne!(
        stated,
        Verdict::Committed,
        "a transaction without writes creates no version"
    );
    let receipt = apply(&mut db, &request, stated, "tag-2").unwrap();
    assert_eq!((receipt.sequence, receipt.events), (1, 0));
    assert_eq!(db.applied().0.through, 1);
    assert_eq!(db.installed().unwrap().as_deref(), Some("tag-2"));
    let event = db.event(1).unwrap();
    assert!(matches!(event.marker.kind, Kind::Control));
    assert!(event.documents.is_empty());
    let view = db.view(0, 0, None).unwrap();
    assert!(
        db.point(0, &view, 1, Select::Latest)
            .unwrap()
            .document
            .is_none()
    );
    assert!(db.feed(0, &view, None, 4).unwrap().items.is_empty());
    assert_eq!(
        db.retry_decision(&request).unwrap(),
        Some(Decision {
            receipt,
            verdict: stated
        })
    );
    // A committed slot after an abort keeps its own position and delivery.
    let next = input(&mut db, 0, 3, vec![write(1, "red")]);
    let stated = planned(&mut db, &next);
    assert_eq!(stated, Verdict::Committed);
    let receipt = apply(&mut db, &next, stated, "tag-2b").unwrap();
    assert_eq!(receipt.sequence, 2);
    let view = db.view(0, 0, None).unwrap();
    let deliveries = db.feed(0, &view, None, 8).unwrap().items;
    assert_eq!(deliveries.len(), 1);
    assert_eq!((deliveries[0].position, deliveries[0].request), (2, 3));
    db.rebuild(0, 0).unwrap();
    assert_eq!(
        db.point(0, &view, 1, Select::Latest)
            .unwrap()
            .document
            .unwrap()
            .edit,
        Edit::Put("red".into())
    );
}

#[test]
fn a_stale_policy_is_recorded_as_a_policy_abort() {
    let (_dir, mut db) = replica();
    let stale = input(&mut db, 0, 3, vec![write(1, "red")]);
    let base = db.view(0, 0, None).unwrap();
    db.commit(
        0,
        &Request {
            id: 90,
            base,
            action: Action::Policy(Rule::Deny(3, true)),
        },
    )
    .unwrap();
    let stated = planned(&mut db, &stale);
    assert_eq!(
        stated,
        Verdict::Policy,
        "authorization changed after the pin"
    );
    let receipt = apply(&mut db, &stale, stated, "tag-3").unwrap();
    assert_eq!(receipt.events, 0);
    let event = db.event(receipt.sequence).unwrap();
    assert!(matches!(event.marker.kind, Kind::Control));
    assert!(event.documents.is_empty());
    let view = db.view(0, 0, None).unwrap();
    assert!(
        db.point(0, &view, 1, Select::Latest)
            .unwrap()
            .document
            .is_none(),
        "an abort creates no version"
    );
}

#[test]
fn a_certified_commit_applies_at_the_current_tip_not_at_its_old_pin() {
    let (_dir, mut db) = replica();
    let first = input(&mut db, 0, 4, vec![write(1, "red")]);
    let stated = planned(&mut db, &first);
    apply(&mut db, &first, stated, "tag-4").unwrap();
    let base = db.view(0, 0, None).unwrap();
    db.commit(
        0,
        &Request {
            id: 91,
            base,
            action: Action::Update(vec![write(1, "blue")]),
        },
    )
    .unwrap_or_else(|error| panic!("ordinary update after a decision: {error:?}"));
    // The second decision still plans over the first pin.
    let stale = Input {
        actor: 0,
        id: 5,
        base: first.base.clone(),
        reads: vec![],
        spans: vec![],
        writes: vec![write(1, "green")],
        unique: vec![],
    };
    let stated = planned(&mut db, &stale);
    assert_eq!(stated, Verdict::Committed, "an unread key is a blind put");
    let receipt = apply(&mut db, &stale, stated, "tag-5").unwrap();
    assert_eq!(receipt.sequence, 3);
    let view = db.view(0, 0, None).unwrap();
    let document = db
        .point(0, &view, 1, Select::Latest)
        .unwrap()
        .document
        .unwrap();
    assert_eq!(document.edit, Edit::Put("green".into()));
    assert_eq!(document.id.transaction, 3);
    assert_eq!(document.previous.map(|id| id.transaction), Some(2));
}

#[test]
fn an_exact_retry_after_distant_writes_returns_the_original_receipt() {
    let (_dir, mut db) = replica();
    let request = input(&mut db, 0, 6, vec![write(1, "red")]);
    let stated = planned(&mut db, &request);
    let receipt = apply(&mut db, &request, stated, "tag-6").unwrap();
    for id in 92..=94 {
        let base = db.view(0, 0, None).unwrap();
        db.commit(
            0,
            &Request {
                id,
                base,
                action: Action::Update(vec![write(2, "ash")]),
            },
        )
        .unwrap();
    }
    assert_eq!(db.applied().0.through, 4);
    assert_eq!(
        db.retry_decision(&request).unwrap(),
        Some(Decision {
            receipt,
            verdict: stated
        })
    );
    assert_eq!(db.applied().0.through, 4, "a retry publishes nothing");
}

#[test]
fn validation_answers_an_applied_request_and_clears_a_fresh_one() {
    let (_dir, mut db) = replica();
    let request = input(&mut db, 0, 7, vec![write(1, "red")]);
    let stated = planned(&mut db, &request);
    assert_eq!(
        db.validate_command(0, &request.request(stated)),
        Ok(None),
        "a fresh command validates without publishing"
    );
    assert_eq!(db.applied().0.through, 0);
    let receipt = apply(&mut db, &request, stated, "tag-7").unwrap();
    assert_eq!(
        db.validate_command(0, &request.request(stated)),
        Ok(Some(receipt))
    );
}

#[test]
fn a_changed_replay_is_refused() {
    let (_dir, mut db) = replica();
    let request = input(&mut db, 0, 8, vec![write(1, "red")]);
    let stated = planned(&mut db, &request);
    apply(&mut db, &request, stated, "tag-8").unwrap();
    let changed = Input {
        actor: 0,
        id: 8,
        base: request.base.clone(),
        reads: vec![],
        spans: vec![],
        writes: vec![write(1, "blue")],
        unique: vec![],
    };
    assert_eq!(db.retry_decision(&changed), Err(Error::Mismatch));
    assert_eq!(
        db.validate_command(0, &changed.request(stated)),
        Err(Error::Mismatch)
    );
    assert_eq!(
        db.apply_replicated(0, &changed.request(stated), "tag-8b"),
        Err(Error::Mismatch)
    );
    let flipped = Request {
        id: 8,
        base: request.base.clone(),
        action: Action::Checked(Box::new(Certified {
            input: request.clone(),
            linked: false,
            verdict: if stated == Verdict::Committed {
                Verdict::ReadOnly
            } else {
                Verdict::Committed
            },
        })),
    };
    assert_eq!(db.validate_command(0, &flipped), Err(Error::Mismatch));
    assert_eq!(
        db.apply_replicated(0, &flipped, "tag-8c"),
        Err(Error::Mismatch)
    );
}

#[test]
fn a_relabelled_or_future_base_is_refused() {
    let (_dir, mut db) = replica();
    let request = input(&mut db, 0, 13, vec![write(1, "red")]);
    let mut relabelled = request.clone();
    relabelled.base.policy += 1;
    assert_eq!(db.retry_decision(&relabelled), Err(Error::Mismatch));
    let mut ahead = request.clone();
    ahead.base.cut.group = 4;
    ahead.base.cut.through = 4;
    assert_eq!(db.retry_decision(&ahead), Err(Error::Stale));
    assert!(db.retry_decision(&request).unwrap().is_none());
    assert_eq!(db.applied().0.through, 0);
}

#[test]
fn a_forged_verdict_or_envelope_is_refused() {
    let (_dir, mut db) = replica();
    let pinned = db.view(0, 0, None).unwrap();
    db.commit(
        0,
        &Request {
            id: 95,
            base: pinned.clone(),
            action: Action::Policy(Rule::Deny(3, true)),
        },
    )
    .unwrap();
    let request = Input {
        actor: 0,
        id: 9,
        base: pinned,
        reads: vec![],
        spans: vec![],
        writes: vec![write(1, "red")],
        unique: vec![],
    };
    let honest = planned(&mut db, &request);
    assert_eq!(honest, Verdict::Policy);
    let forged = Request {
        id: 9,
        base: request.base.clone(),
        action: Action::Checked(Box::new(Certified {
            input: request.clone(),
            linked: false,
            verdict: Verdict::Committed,
        })),
    };
    assert_eq!(
        db.validate_command(0, &forged),
        Err(Error::Mismatch),
        "the replica replays the certified verdict"
    );
    assert_eq!(
        db.apply_replicated(0, &forged, "tag-9"),
        Err(Error::Mismatch),
        "a forged commit never reaches the catalog"
    );
    assert_eq!(db.applied().0.through, 1, "only the policy rule applied");
    let moved = Request {
        id: 10,
        base: request.base.clone(),
        action: Action::Checked(Box::new(Certified {
            input: request.clone(),
            linked: false,
            verdict: honest,
        })),
    };
    assert_eq!(db.validate_command(0, &moved), Err(Error::Mismatch));
    assert_eq!(
        db.validate_command(1, &request.request(honest)),
        Err(Error::Mismatch)
    );
}

#[test]
fn an_ordinary_request_id_cannot_be_reclaimed_by_a_decision() {
    let (_dir, mut db) = replica();
    let base = db.view(0, 0, None).unwrap();
    db.commit(
        0,
        &Request {
            id: 11,
            base,
            action: Action::Update(vec![write(1, "red")]),
        },
    )
    .unwrap();
    let request = input(&mut db, 0, 11, vec![write(2, "ash")]);
    assert_eq!(db.retry_decision(&request), Err(Error::Mismatch));
    let stated = Verdict::Committed;
    assert_eq!(
        db.apply_replicated(0, &request.request(stated), "tag-11"),
        Err(Error::Mismatch)
    );
}

#[test]
fn a_public_commit_refuses_a_certified_decision() {
    let (_dir, mut db) = replica();
    let request = input(&mut db, 0, 12, vec![write(1, "red")]);
    let stated = planned(&mut db, &request);
    assert_eq!(
        db.commit(0, &request.request(stated)),
        Err(Error::Forbidden),
        "only the replicated path trusts a certified decision"
    );
    assert_eq!(db.applied().0.through, 0);
}
