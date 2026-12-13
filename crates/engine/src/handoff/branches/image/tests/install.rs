use super::*;

#[test]
fn pinned_policy_does_not_depend_on_the_number_of_prior_revisions() {
    let dir = tempfile::tempdir().unwrap();
    let cluster = Cluster::new(dir.path());
    let (mut donor, _, _) = cluster.replica("donor");
    for id in 1..=128 {
        apply(
            &mut donor,
            0,
            id,
            Action::Policy(Rule::Deny(2, id % 2 == 0)),
        );
    }
    let tag = apply(
        &mut donor,
        0,
        129,
        Action::Update(vec![put(1, 3, "visible")]),
    );
    apply(&mut donor, 0, 130, Action::Policy(Rule::Erase(2)));
    assert_eq!(donor.image(129, &tag).unwrap().policy, 128);
}

#[test]
fn materialized_owner_must_match_the_ordered_request() {
    let dir = tempfile::tempdir().unwrap();
    let cluster = Cluster::new(dir.path());
    let (mut donor, _, _) = cluster.replica("donor");
    let base = donor.view(0, 0, None).unwrap();
    let request = Request {
        id: 1,
        base,
        action: Action::Fork { child: 1, owner: 1 },
    };
    let tag = apply(&mut donor, 0, 1, request.action.clone());
    let mut image = donor.image(1, &tag).unwrap();
    image.bind_command(0, &request, 1, &tag).unwrap();
    let (_, text) = check::find(&image.request.mutations, &anchor_key(1)).unwrap();
    let mut anchor: Anchor = parse(text).unwrap();
    anchor.owner = 2;
    set(
        &mut image.request,
        &anchor_key(1),
        &encode(&anchor).unwrap(),
    );
    assert_eq!(
        image.bind_command(0, &request, 1, &tag),
        Err(Error::Mismatch)
    );
}

#[test]
fn a_policy_slot_installs_its_exact_revision() {
    let dir = tempfile::tempdir().unwrap();
    let cluster = Cluster::new(dir.path());
    let (mut donor, _, _) = cluster.replica("donor");
    let (mut learner, _, _) = cluster.replica("learner");
    let first = seed(&mut donor);
    let second = apply(&mut donor, 0, 2, Action::Policy(Rule::Deny(2, true)));
    let third = apply(
        &mut donor,
        0,
        3,
        Action::Update(vec![put(1, 60, "red green")]),
    );
    install(&mut donor, &mut learner, 1, &first);
    install(&mut donor, &mut learner, 2, &second);
    assert_eq!(learner.applied().1, 2);
    let view = learner.view(0, 0, None).unwrap();
    assert_eq!(
        learner
            .point(0, &view, 2, Select::Latest)
            .unwrap()
            .document
            .unwrap()
            .edit,
        Edit::Denied
    );
    install(&mut donor, &mut learner, 3, &third);
    assert_eq!(learner.applied(), donor.applied());
    agree(&mut donor, &mut learner, 0, 0);

    let (mut rolled, _, _) = cluster.replica("rolled");
    rolled
        .install_image(&donor.image(1, &first).unwrap(), 1, &first)
        .unwrap();
    let mut altered = donor.image(2, &second).unwrap();
    set(
        &mut altered.request,
        ACCESS,
        &encode(&Policy {
            revision: 2,
            blocked: BTreeSet::new(),
            denied: BTreeSet::new(),
            erased: BTreeSet::new(),
        })
        .unwrap(),
    );
    refused(&mut rolled, &altered, 2, &second);
}

#[test]
fn a_fork_slot_installs_the_parent_directory_at_its_base_cut() {
    let dir = tempfile::tempdir().unwrap();
    let cluster = Cluster::new(dir.path());
    let (mut donor, _, _) = cluster.replica("donor");
    let (mut learner, _, _) = cluster.replica("learner");
    let first = seed(&mut donor);
    let fork = apply(&mut donor, 0, 2, Action::Fork { child: 1, owner: 1 });
    let child = apply(
        &mut donor,
        1,
        3,
        Action::Update(vec![put(1, 31, "child red"), put(17, 31, "child green")]),
    );
    let parent = apply(
        &mut donor,
        0,
        4,
        Action::Update(vec![put(1, 32, "parent blue")]),
    );
    install(&mut donor, &mut learner, 1, &first);

    let inherited = donor.image(2, &fork).unwrap();
    let anchor = inherited
        .request
        .mutations
        .iter()
        .find(|m| m.entity.starts_with("anchor/"))
        .unwrap()
        .entity
        .clone();
    let mut extra_key = inherited.clone();
    let mut anchor_value: Anchor = parse(
        inherited
            .request
            .mutations
            .iter()
            .find(|m| m.entity == anchor)
            .unwrap()
            .operation
            .payload()
            .unwrap(),
    )
    .unwrap();
    anchor_value.private_keys.insert(3);
    set(
        &mut extra_key.request,
        &anchor,
        &encode(&anchor_value).unwrap(),
    );
    refused(&mut learner, &extra_key, 2, &fork);

    let mut derived = inherited.clone();
    let mut moved = anchor_value;
    moved.private_keys.clear();
    moved.ancestors.clear();
    set(&mut derived.request, &anchor, &encode(&moved).unwrap());
    refused(&mut learner, &derived, 2, &fork);

    learner.install_image(&inherited, 2, &fork).unwrap();
    install(&mut donor, &mut learner, 3, &child);
    install(&mut donor, &mut learner, 4, &parent);
    assert_eq!(learner.applied(), donor.applied());
    assert_eq!(learner.view(0, 1, None), Err(Error::Forbidden));
    agree(&mut donor, &mut learner, 1, 1);
    agree(&mut donor, &mut learner, 0, 0);
}

#[test]
fn a_body_lost_before_publication_leaves_the_prefix_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let cluster = Cluster::new(dir.path());
    let (mut donor, _, _) = cluster.replica("donor");
    let (mut learner, pair, _) = cluster.replica("learner");
    let first = seed(&mut donor);
    let second = apply(&mut donor, 0, 2, Action::Update(vec![put(1, 41, "blue")]));
    install(&mut donor, &mut learner, 1, &first);
    let image = donor.image(2, &second).unwrap();
    for piece in image.pieces.iter().flatten() {
        pair.lose(&piece.text);
    }
    let before = learner.applied();
    assert_eq!(
        learner.install_image(&image, 2, &second),
        Err(Error::Storage(Fault::Unavailable))
    );
    assert_eq!(learner.applied(), before);
    pair.heal();
    learner.install_image(&image, 2, &second).unwrap();
    assert_eq!(learner.applied(), donor.applied());
    agree(&mut donor, &mut learner, 0, 0);
}

#[test]
fn an_installed_prefix_extends_without_a_rebuild() {
    let dir = tempfile::tempdir().unwrap();
    let cluster = Cluster::new(dir.path());
    let (mut donor, _, _) = cluster.replica("donor");
    let (mut learner, _, _) = cluster.replica("learner");
    let first = seed(&mut donor);
    let second = apply(&mut donor, 0, 2, Action::Update(vec![put(1, 41, "blue")]));
    install(&mut donor, &mut learner, 1, &first);
    install(&mut donor, &mut learner, 2, &second);
    let own = apply(
        &mut learner,
        0,
        3,
        Action::Update(vec![put(1, 70, "own green green")]),
    );
    assert_eq!(learner.applied().0.through, 3);
    let view = learner.view(0, 0, None).unwrap();
    assert_eq!(
        learner
            .point(0, &view, 1, Select::Latest)
            .unwrap()
            .document
            .unwrap()
            .edit,
        Edit::Put("own green green".into())
    );
    assert_eq!(learner.take_work().1.blocks, 1);
    assert_eq!(learner.image(3, &own).unwrap().slot, 3);
}
