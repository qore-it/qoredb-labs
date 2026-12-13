use super::*;

#[test]
fn staging_refuses_reserved_denied_and_erased_writes() {
    let (_tmp, root) = voter("reserved");
    let bodies = Bodies::create(&root, Design::Detached).expect("bodies");
    let prior = head();
    let mut work = Work::default();
    let reserved = command(
        81,
        Action::Update(vec![Write {
            key: RESERVED_KEY,
            time: 1,
            edit: Edit::Put("x".into()),
        }]),
    );
    assert!(matches!(
        bodies.stage(&prior, &reserved, &mut work),
        Err(Failure::Invalid)
    ));
    let denied = command(
        82,
        Action::Update(vec![Write {
            key: 9,
            time: 1,
            edit: Edit::Denied,
        }]),
    );
    assert!(matches!(
        bodies.stage(&prior, &denied, &mut work),
        Err(Failure::Invalid)
    ));
    let erased = command(
        83,
        Action::Update(vec![Write {
            key: 9,
            time: 1,
            edit: Edit::Erased,
        }]),
    );
    assert!(matches!(
        bodies.stage(&prior, &erased, &mut work),
        Err(Failure::Invalid)
    ));
    assert_eq!(work.staged, 0);
}

#[test]
fn resolve_refuses_invalid_writes_in_a_complete_record() {
    let (_tmp, root) = voter("complete-invalid");
    let bodies = Bodies::create(&root, Design::Complete).expect("bodies");
    let prior = head();
    for (id, key, edit) in [
        (84, RESERVED_KEY, Edit::Put("x".into())),
        (85, 9, Edit::Denied),
        (86, 9, Edit::Erased),
    ] {
        let command = command(id, Action::Update(vec![Write { key, time: 1, edit }]));
        let stored = Stored::Complete {
            prior: prior.clone(),
            command: command.clone(),
        };
        assert_eq!(
            resolve(&bodies, &prior, &command, &stored),
            Err(Failure::Invalid)
        );
    }
}

#[test]
fn arm_parts_refuse_invalid_writes() {
    let prior = head();
    let denied = command(
        87,
        Action::Update(vec![Write {
            key: 200,
            time: 1,
            edit: Edit::Denied,
        }]),
    );
    let guard = digest(&encode(&(&prior, &denied)).expect("encode"));
    let fragment = encode(&Fragment {
        guard: guard.clone(),
        lane: 1,
        values: vec![None],
    })
    .expect("encode");
    let (_tmp, root) = forge("denied-slot", ["", &fragment]);
    let bodies = Bodies::open(&root, Design::Detached).expect("bodies");
    let record = Detached {
        prior: prior.clone(),
        guard: guard.clone(),
        id: 87,
        actor: 2,
        base: view(),
        body: Body::Writes(vec![Slot {
            lane: 1,
            at: 0,
            key: 200,
            time: 1,
            tag: Tag::Denied,
        }]),
        lanes: [None, Some(reference(&fragment, 1))],
    };
    assert_eq!(
        resolve(&bodies, &prior, &denied, &Stored::Detached(record)),
        Err(Failure::Invalid)
    );

    let ticket = Ticket {
        lane: 1,
        guard: guard.clone(),
        slot: prior.slot + 1,
        id: 87,
        actor: 2,
        base: view(),
        count: 1,
        body: Body::Writes(vec![Entry {
            ord: 0,
            key: 200,
            time: 1,
            tag: Tag::Denied,
            value: None,
        }]),
    };
    let text = encode(&ticket).expect("encode");
    let (_other, root) = forge("denied-ticket", ["", &text]);
    let bodies = Bodies::open(&root, Design::Participant).expect("bodies");
    let stored = Stored::Participant(Participant {
        prior: prior.clone(),
        guard,
        total: 1,
        lanes: [None, Some(reference(&text, 1))],
    });
    assert_eq!(
        resolve(&bodies, &prior, &denied, &stored),
        Err(Failure::Invalid)
    );
}

#[test]
fn control_bodies_must_carry_fork_or_policy() {
    let (_tmp, root) = voter("control-tag");
    let prior = head();
    let command = update(88, &[(9, "x")]);
    let guard = digest(&encode(&(&prior, &command)).expect("encode"));
    let bodies = Bodies::create(&root, Design::Detached).expect("bodies");
    let record = Detached {
        prior: prior.clone(),
        guard: guard.clone(),
        id: 88,
        actor: 2,
        base: view(),
        body: Body::Control(Action::Update(vec![Write {
            key: 9,
            time: 10,
            edit: Edit::Put("x".into()),
        }])),
        lanes: [None, None],
    };
    assert_eq!(
        resolve(&bodies, &prior, &command, &Stored::Detached(record)),
        Err(Failure::Corrupt)
    );

    let ticket = Ticket {
        lane: 1,
        guard: guard.clone(),
        slot: prior.slot + 1,
        id: 88,
        actor: 2,
        base: view(),
        count: 0,
        body: Body::Control(Action::Update(vec![Write {
            key: 9,
            time: 10,
            edit: Edit::Put("x".into()),
        }])),
    };
    let text = encode(&ticket).expect("encode");
    let (_other, root) = forge("control-tag-ticket", ["", &text]);
    let bodies = Bodies::open(&root, Design::Participant).expect("bodies");
    let stored = Stored::Participant(Participant {
        prior: prior.clone(),
        guard,
        total: 0,
        lanes: [None, Some(reference(&text, 0))],
    });
    assert_eq!(
        resolve(&bodies, &prior, &command, &stored),
        Err(Failure::Corrupt)
    );
}
