use super::*;

#[test]
fn detached_refuses_a_same_length_wrong_object() {
    let prior = head();
    let command = update(12, &[(9, "alpha")]);
    let guard = digest(&encode(&(&prior, &command)).expect("encode"));
    let slot = Slot {
        lane: 0,
        at: 0,
        key: 9,
        time: 10,
        tag: Tag::Put,
    };
    let honest = encode(&Fragment {
        guard: guard.clone(),
        lane: 0,
        values: vec![Some("alpha".to_owned())],
    })
    .expect("encode");
    let tampered = encode(&Fragment {
        guard: guard.clone(),
        lane: 0,
        values: vec![Some("alphb".to_owned())],
    })
    .expect("encode");
    assert_eq!(honest.len(), tampered.len(), "same encoded length");

    let (_tmp, root) = forge("tamper", [&honest, ""]);
    let bodies = Bodies::open(&root, Design::Detached).expect("bodies");
    let record = Detached {
        prior: prior.clone(),
        guard: guard.clone(),
        id: 12,
        actor: 2,
        base: view(),
        body: Body::Writes(vec![slot]),
        lanes: [Some(reference(&honest, 1)), None],
    };
    assert_eq!(
        resolve(&bodies, &prior, &command, &Stored::Detached(record)).expect("resolve"),
        command
    );

    let (_other, shifted) = forge("tamper-store", [&tampered, ""]);
    let bodies = Bodies::open(&shifted, Design::Detached).expect("bodies");
    let record = Detached {
        prior: prior.clone(),
        guard,
        id: 12,
        actor: 2,
        base: view(),
        body: Body::Writes(vec![slot]),
        lanes: [Some(reference(&tampered, 1)), None],
    };
    assert_eq!(
        resolve(&bodies, &prior, &command, &Stored::Detached(record)),
        Err(Failure::Corrupt)
    );
}

#[test]
fn detached_and_participant_refuse_lost_bodies() {
    for design in [Design::Detached, Design::Participant] {
        let (_tmp, root) = voter("staged");
        let (_empty, empty) = voter("empty");
        let prior = head();
        let command = mixed(13);
        let bodies = Bodies::create(&root, design).expect("bodies");
        let (stored, _) = stage(&bodies, &prior, &command);
        drop(bodies);
        let bodies = Bodies::create(&empty, design).expect("empty bodies");
        assert_eq!(
            resolve(&bodies, &prior, &command, &stored),
            Err(Failure::Unavailable)
        );
    }
}

#[test]
fn detached_refuses_mixed_or_incomplete_lane_parts() {
    let (_tmp, root) = voter("lanes");
    let prior = head();
    let command = mixed(14);
    let bodies = Bodies::create(&root, Design::Detached).expect("bodies");
    let (stored, _) = stage(&bodies, &prior, &command);
    let Stored::Detached(record) = &stored else {
        panic!("detached arm")
    };

    let mut swapped = record.clone();
    swapped.lanes.swap(0, 1);
    assert_eq!(
        resolve(&bodies, &prior, &command, &Stored::Detached(swapped)),
        Err(Failure::Corrupt)
    );

    let mut missing = record.clone();
    missing.lanes[0] = None;
    assert_eq!(
        resolve(&bodies, &prior, &command, &Stored::Detached(missing)),
        Err(Failure::Corrupt)
    );

    let mut short = record.clone();
    short.lanes[1].as_mut().expect("right part").count = 1;
    assert_eq!(
        resolve(&bodies, &prior, &command, &Stored::Detached(short)),
        Err(Failure::Corrupt)
    );

    let mut broken = record.clone();
    if let Body::Writes(slots) = &mut broken.body {
        slots[0].at = 1;
    }
    assert_eq!(
        resolve(&bodies, &prior, &command, &Stored::Detached(broken)),
        Err(Failure::Corrupt)
    );

    let mut extra = record.clone();
    if let Body::Writes(slots) = &mut extra.body {
        slots.push(slots[0]);
    }
    assert_eq!(
        resolve(&bodies, &prior, &command, &Stored::Detached(extra)),
        Err(Failure::Corrupt)
    );
}

#[test]
fn staging_refuses_over_limit_commands() {
    let (_tmp, root) = voter("limits");
    let bodies = Bodies::create(&root, Design::Detached).expect("bodies");
    let prior = head();
    let mut work = Work::default();
    let many: Vec<Write> = (0..MAX_WRITES + 1)
        .map(|key| Write {
            key: key as u8,
            time: 1,
            edit: Edit::Put("x".into()),
        })
        .collect();
    assert!(matches!(
        bodies.stage(&prior, &command(2, Action::Update(many)), &mut work),
        Err(Failure::Limit)
    ));
    let big = Write {
        key: 1,
        time: 1,
        edit: Edit::Put("x".repeat(MAX_VALUE + 1)),
    };
    assert!(matches!(
        bodies.stage(&prior, &command(3, Action::Update(vec![big])), &mut work),
        Err(Failure::Limit)
    ));
    let duplicate = vec![
        Write {
            key: 5,
            time: 1,
            edit: Edit::Delete("a".into()),
        },
        Write {
            key: 5,
            time: 2,
            edit: Edit::Put("b".into()),
        },
    ];
    assert!(matches!(
        bodies.stage(&prior, &command(4, Action::Update(duplicate)), &mut work),
        Err(Failure::Invalid)
    ));
    assert_eq!(work.staged, 0, "refused work stages no object");
}

#[test]
fn participant_refuses_contradictory_participation() {
    let prior = head();
    let command = mixed(41);
    let guard = digest(&encode(&(&prior, &command)).expect("encode"));
    let slot = prior.slot + 1;
    let left = Ticket {
        lane: 0,
        guard: guard.clone(),
        slot,
        id: 41,
        actor: 2,
        base: view(),
        count: 1,
        body: Body::Writes(vec![Entry {
            ord: 0,
            key: 9,
            time: 10,
            tag: Tag::Put,
            value: Some("alpha".to_owned()),
        }]),
    };
    let mut right = Ticket {
        lane: 1,
        guard: guard.clone(),
        slot,
        id: 41,
        actor: 2,
        base: view(),
        count: 2,
        body: Body::Writes(vec![
            Entry {
                ord: 1,
                key: 200,
                time: 10,
                tag: Tag::Put,
                value: Some("bravo".to_owned()),
            },
            Entry {
                ord: 2,
                key: 130,
                time: 10,
                tag: Tag::Put,
                value: Some("charlie".to_owned()),
            },
        ]),
    };
    let left_text = encode(&left).expect("encode");
    let right_text = encode(&right).expect("encode");
    let (_tmp, root) = forge("agreement", [&left_text, &right_text]);
    let bodies = Bodies::open(&root, Design::Participant).expect("bodies");
    let honest = Participant {
        prior: prior.clone(),
        guard: guard.clone(),
        total: 3,
        lanes: [
            Some(reference(&left_text, 1)),
            Some(reference(&right_text, 2)),
        ],
    };
    assert_eq!(
        resolve(
            &bodies,
            &prior,
            &command,
            &Stored::Participant(honest.clone())
        )
        .expect("resolve"),
        command
    );
    let mut over = honest.clone();
    over.total = 4;
    assert_eq!(
        resolve(&bodies, &prior, &command, &Stored::Participant(over)),
        Err(Failure::Corrupt)
    );
    let mut partial = honest.clone();
    partial.lanes[1] = None;
    assert_eq!(
        resolve(&bodies, &prior, &command, &Stored::Participant(partial)),
        Err(Failure::Corrupt)
    );

    if let Body::Writes(entries) = &mut right.body {
        entries[0].ord = 0;
    }
    let duplicate = encode(&right).expect("encode");
    let (_gap, root) = forge("agreement-gap", [&left_text, &duplicate]);
    let bodies = Bodies::open(&root, Design::Participant).expect("bodies");
    let gap = Participant {
        prior: prior.clone(),
        guard: guard.clone(),
        total: 3,
        lanes: [
            Some(reference(&left_text, 1)),
            Some(reference(&duplicate, 2)),
        ],
    };
    assert_eq!(
        resolve(&bodies, &prior, &command, &Stored::Participant(gap)),
        Err(Failure::Corrupt)
    );

    let mut discord = right.clone();
    discord.id = 42;
    let discord_text = encode(&discord).expect("encode");
    let (_split, root) = forge("agreement-split", [&left_text, &discord_text]);
    let bodies = Bodies::open(&root, Design::Participant).expect("bodies");
    let split = Participant {
        prior: prior.clone(),
        guard,
        total: 3,
        lanes: [
            Some(reference(&left_text, 1)),
            Some(reference(&discord_text, 2)),
        ],
    };
    assert_eq!(
        resolve(&bodies, &prior, &command, &Stored::Participant(split)),
        Err(Failure::Corrupt)
    );
}

#[test]
fn resolve_binds_the_exact_prior_and_next() {
    for design in [Design::Complete, Design::Detached, Design::Participant] {
        let (_tmp, root) = voter("binding");
        let prior = head();
        let command = mixed(51);
        let bodies = Bodies::create(&root, design).expect("bodies");
        let (stored, _) = stage(&bodies, &prior, &command);
        let accepted = after(&prior, &command);
        let mut work = Work::default();
        let mut wrong = accepted.clone();
        wrong.digest = digest("wrong");
        assert_eq!(
            bodies.resolve(&prior, &wrong, &stored, &mut work),
            Err(Failure::Corrupt)
        );
        let mut earlier = prior.clone();
        earlier.slot += 1;
        assert_eq!(
            bodies.resolve(&earlier, &accepted, &stored, &mut work),
            Err(Failure::Corrupt)
        );
        assert_eq!(
            bodies
                .resolve(&prior, &accepted, &stored, &mut work)
                .expect("resolve"),
            command
        );
    }
}
