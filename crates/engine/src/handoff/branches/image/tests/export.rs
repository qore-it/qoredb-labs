use super::*;

#[test]
fn an_image_travels_as_bytes_and_installs_from_the_copied_text() {
    let dir = tempfile::tempdir().unwrap();
    let cluster = Cluster::new(dir.path());
    let (mut donor, _, _) = cluster.replica("donor");
    let (mut learner, _, _) = cluster.replica("learner");
    let tag = seed(&mut donor);
    let image: crate::handoff::branches::Image = donor.image(1, &tag).unwrap();
    let text = serde_json::to_string(&image).unwrap();
    let copied: crate::handoff::branches::Image = serde_json::from_str(&text).unwrap();
    assert_eq!(copied, image);
    learner.install_image(&copied, 1, &tag).unwrap();
    assert_eq!(learner.applied(), donor.applied());
    agree(&mut donor, &mut learner, 0, 0);
}

#[test]
fn an_installed_prefix_is_identical_and_rebuilds_no_index() {
    let dir = tempfile::tempdir().unwrap();
    let cluster = Cluster::new(dir.path());
    let (mut donor, _, _) = cluster.replica("donor");
    let (mut learner, pair, path) = cluster.replica("learner");
    let tags = [
        seed(&mut donor),
        apply(
            &mut donor,
            0,
            2,
            Action::Update(vec![put(1, 40, "blue"), delete(2, 40)]),
        ),
        apply(
            &mut donor,
            0,
            3,
            Action::Update(vec![
                restore(2, 50, "green green"),
                put(1, 50, "red blue"),
                put(9, 50, "green red"),
            ]),
        ),
    ];
    for (index, tag) in tags.iter().enumerate() {
        let slot = index as u64 + 1;
        install(&mut donor, &mut learner, slot, tag);
    }
    assert_eq!(learner.applied(), donor.applied());
    // both lane bodies per slot staged, one exact catalog commit each
    let (work, index) = learner.take_work();
    assert_eq!((work.puts, work.closes), (6, 3));
    assert_eq!(
        (
            index.blocks,
            index.rows,
            index.postings,
            index.base_writes,
            index.delta_writes,
            index.block_bytes
        ),
        (0, 0, 0, 0, 0, 0)
    );
    assert_eq!(
        learner.catalog_info().unwrap().head,
        donor.catalog_info().unwrap().head
    );
    agree(&mut donor, &mut learner, 0, 0);
    drop(learner);
    let mut reopened = BranchStore::open_replica(&path, pair).unwrap();
    assert_eq!(reopened.applied(), donor.applied());
    agree(&mut donor, &mut reopened, 0, 0);
}

#[test]
fn a_pinned_slot_below_the_serving_tip_still_exports() {
    let dir = tempfile::tempdir().unwrap();
    let cluster = Cluster::new(dir.path());
    let (mut donor, _, _) = cluster.replica("donor");
    let (mut learner, _, _) = cluster.replica("learner");
    let tags = [
        seed(&mut donor),
        apply(&mut donor, 0, 2, Action::Update(vec![put(1, 41, "blue")])),
        apply(&mut donor, 0, 3, Action::Update(vec![put(9, 50, "green")])),
    ];
    // The donor serves at slot three while the learner asks for older cuts.
    let images: Vec<_> = tags
        .iter()
        .enumerate()
        .map(|(index, tag)| (index as u64 + 1, tag, donor.image(index as u64 + 1, tag)))
        .map(|(slot, tag, image)| (slot, tag.clone(), image.unwrap()))
        .collect();
    for (slot, tag, image) in &images {
        learner.install_image(image, *slot, tag).unwrap();
    }
    assert_eq!(learner.applied(), donor.applied());
    agree(&mut donor, &mut learner, 0, 0);
}

#[test]
fn installing_the_same_image_again_publishes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let cluster = Cluster::new(dir.path());
    let (mut donor, _, _) = cluster.replica("donor");
    let (mut learner, _, _) = cluster.replica("learner");
    let tag = seed(&mut donor);
    let image = donor.image(1, &tag).unwrap();
    learner.install_image(&image, 1, &tag).unwrap();
    let head = learner.catalog_info().unwrap().head;
    learner.take_work();
    learner.install_image(&image, 1, &tag).unwrap();
    let (work, index) = learner.take_work();
    assert_eq!((work.closes, work.puts, index.blocks), (0, 0, 0));
    assert_eq!(learner.catalog_info().unwrap().head, head);
    assert_eq!(
        learner.install_image(&image, 1, "another"),
        Err(Error::Mismatch)
    );
    assert_eq!(learner.install_image(&image, 2, &tag), Err(Error::Mismatch));
    assert_eq!(donor.image(1, "another"), Err(Error::Mismatch));
}

#[test]
fn only_the_next_slot_of_the_installed_prefix_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let cluster = Cluster::new(dir.path());
    let (mut donor, _, _) = cluster.replica("donor");
    let (mut learner, _, _) = cluster.replica("learner");
    let first = seed(&mut donor);
    let second = apply(&mut donor, 0, 2, Action::Update(vec![put(1, 41, "blue")]));
    let third = apply(&mut donor, 0, 3, Action::Update(vec![put(1, 51, "green")]));
    let two = donor.image(2, &second).unwrap();
    assert_eq!(learner.install_image(&two, 2, &second), Err(Error::Stale));
    let one = donor.image(1, &first).unwrap();
    learner.install_image(&one, 1, &first).unwrap();
    let mut forged = two.clone();
    forged.prior = Some(digest("elsewhere"));
    assert_eq!(
        learner.install_image(&forged, 2, &second),
        Err(Error::Mismatch)
    );
    assert_eq!(learner.install_image(&two, 2, &first), Err(Error::Mismatch));
    learner.install_image(&two, 2, &second).unwrap();
    let three = donor.image(3, &third).unwrap();
    let mut ahead = three.clone();
    ahead.slot = 4;
    ahead.checkpoint = 6;
    refused(&mut learner, &ahead, 4, &third);
    let (mut other, _, _) = cluster.replica("other");
    other.install_image(&one, 1, &first).unwrap();
    assert_eq!(other.install_image(&three, 3, &third), Err(Error::Stale));
}

#[test]
fn a_tampered_request_body_or_index_never_publishes() {
    let dir = tempfile::tempdir().unwrap();
    let cluster = Cluster::new(dir.path());
    let (mut donor, _, _) = cluster.replica("donor");
    let (mut learner, _, _) = cluster.replica("learner");
    let first = seed(&mut donor);
    let slot = apply(
        &mut donor,
        0,
        2,
        Action::Update(vec![put(1, 41, "blue blue"), put(9, 41, "green")]),
    );
    let image = donor.image(2, &slot).unwrap();
    learner
        .install_image(&donor.image(1, &first).unwrap(), 1, &first)
        .unwrap();

    for block in ["block/0/0/base", "block/0/1/base"] {
        let mut altered = image.clone();
        set(&mut altered.request, block, "{}");
        refused(&mut learner, &altered, 2, &slot);
        let mut missing = image.clone();
        drop_entity(&mut missing.request, block);
        refused(&mut learner, &missing, 2, &slot);
    }
    for (entity, payload) in [
        ("version/0/1", "3"),
        ("directory/0", "{}"),
        ("anchor/0", "{}"),
        (APPLIED, "\"elsewhere\""),
        (ACCESS, "{}"),
        ("id/2", "1"),
        (ROOT, "{}"),
        ("seal/2", "{}"),
    ] {
        let mut altered = image.clone();
        set(&mut altered.request, entity, payload);
        refused(&mut learner, &altered, 2, &slot);
    }
    let mut missing = image.clone();
    drop_entity(&mut missing.request, "version/0/1");
    refused(&mut learner, &missing, 2, &slot);
    let mut extra = image.clone();
    extra.request.mutations.push(Mutation {
        entity: "block/0/0/delta".into(),
        event_time: None,
        operation: Operation::Put {
            payload: "{}".into(),
        },
    });
    refused(&mut learner, &extra, 2, &slot);
    let mut renamed = image.clone();
    renamed.request.request_id = "publish/3".into();
    refused(&mut learner, &renamed, 2, &slot);
    let mut receipt = image.clone();
    receipt.receipt.events = 0;
    refused(&mut learner, &receipt, 2, &slot);
    let mut foreign = image.clone();
    foreign.domain = StoreId([9; 16]);
    refused(&mut learner, &foreign, 2, &slot);
    let payload = image.request.mutations.last().unwrap().clone();
    let mut next: State = parse(payload.operation.payload().unwrap()).unwrap();
    next.pin.through = 7;
    let mut state = image.clone();
    set(&mut state.request, ROOT, &encode(&next).unwrap());
    refused(&mut learner, &state, 2, &slot);
    for route in 0..2usize {
        let mut piece = image.clone();
        if let Some(body) = piece.pieces[route].as_mut() {
            body.text.push(' ');
        }
        refused(&mut learner, &piece, 2, &slot);
        let mut gap = image.clone();
        gap.pieces[route] = None;
        refused(&mut learner, &gap, 2, &slot);
    }
    learner.install_image(&image, 2, &slot).unwrap();
    agree(&mut donor, &mut learner, 0, 0);
}

#[test]
fn only_nonmoving_roots_quorum_replicas_carry_images() {
    let dir = tempfile::tempdir().unwrap();
    let cluster = Cluster::new(dir.path());
    let (mut donor, _, _) = cluster.replica("donor");
    let tag = seed(&mut donor);
    let image = donor.image(1, &tag).unwrap();

    let plain_pair = Pair::create(&dir.path().join("plain"));
    let mut plain =
        BranchStore::create(&dir.path().join("plain-view"), Plan::Roots, plain_pair).unwrap();
    assert_eq!(plain.image(1, &tag), Err(Error::Invalid));
    assert_eq!(plain.install_image(&image, 1, &tag), Err(Error::Invalid));

    let delta_pair = Pair::create(&dir.path().join("delta"));
    let mut delta = BranchStore::initialize(
        &dir.path().join("delta-view"),
        Plan::Delta,
        delta_pair,
        REPLICATED,
    )
    .unwrap();
    assert_eq!(delta.image(1, &tag), Err(Error::Invalid));
    assert_eq!(delta.install_image(&image, 1, &tag), Err(Error::Invalid));

    let (mut moving, _, _) = cluster.replica("moving");
    let moved = seed(&mut moving);
    moving.start_move().unwrap();
    assert!(moving.advance_move().unwrap());
    assert_eq!(moving.image(1, &moved), Err(Error::Conflict));
    assert_eq!(moving.install_image(&image, 1, &tag), Err(Error::Conflict));
}
