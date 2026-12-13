use super::*;

fn ready() -> (tempfile::TempDir, Store, Tail, Cut) {
    let (dir, store, base) = fixture();
    (dir, store, Tail::new(base), base)
}

#[test]
fn first_frame_binds_the_durable_predecessor_and_staged_object() {
    let (_dir, _store, mut tail, base) = ready();
    let domain = base.store_id;
    let mut prev = state(domain, 6, 4, 1, "commitment/6");
    prev.last_left = 4;
    let next = state(domain, 7, 5, 1, "commitment/7");
    let mut request = publish(domain, 7, 5, "commitment/6", &[(3, 33)]);
    reseal(&mut request, |s| {
        s.objects[0] = Some(crate::handoff::owner::digest("ready"))
    });
    assert_eq!(
        tail.extend(&prev, &next, request.clone()),
        Err(Fault::Corrupt)
    );
    tail.objects[0].push("wrong".into());
    assert_eq!(
        tail.extend(&prev, &next, request.clone()),
        Err(Fault::Corrupt)
    );
    tail.objects[0][0] = "ready".into();
    let mut other = prev.clone();
    other.pin.commitment = "foreign".into();
    assert_eq!(
        tail.extend(&other, &next, request.clone()),
        Err(Fault::Corrupt)
    );
    let mut wrong = next.clone();
    wrong.pin.commitment = "other".into();
    assert_eq!(
        tail.extend(&prev, &wrong, request.clone()),
        Err(Fault::Corrupt)
    );
    assert!(tail.rows.is_empty());
    tail.extend(&prev, &next, request).unwrap();
}

#[test]
fn positions_are_contiguous_fresh_and_exactly_retried() {
    let (_dir, _store, mut tail, base) = ready();
    let domain = base.store_id;
    stage(&mut tail, domain, 1, &[(3, 30)]);
    stage(&mut tail, domain, 2, &[(3, 30)]);
    assert_eq!(tail.rows.len(), 2);

    let held = tail.rows[1].clone();
    assert_eq!(tail.push(held.clone()), Ok(()));
    assert_eq!(tail.rows.len(), 2);

    let mut altered = held.clone();
    altered
        .mutations
        .push(put("branches/v1/policy", None, "later"));
    assert_eq!(tail.push(altered), Err(Fault::Mismatch));

    let mut skipped = held.clone();
    skipped.request_id = format!("publish/{}", base.sequence + 4);
    assert_eq!(tail.push(skipped), Err(Fault::Invalid));

    let mut stale = held;
    stale.request_id = format!("publish/{}", base.sequence);
    assert_eq!(tail.push(stale), Err(Fault::Scope));
    assert_eq!(tail.rows.len(), 2);
}

#[test]
fn only_fresh_canonical_publish_ids_are_admitted() {
    let (_dir, _store, mut tail, base) = ready();
    let domain = base.store_id;
    let request = publish(domain, base.sequence + 1, 1, "commitment/2", &[(3, 30)]);
    for id in [
        "collect/3",
        "publish/",
        "publish/03",
        "publish/-3",
        "publish/3x",
        "publish/0",
        "publish/3 ",
    ] {
        let mut bad = request.clone();
        bad.request_id = id.into();
        assert_eq!(tail.push(bad), Err(Fault::Invalid), "{id}");
    }
    assert!(tail.rows.is_empty());
    assert_eq!(tail.push(request), Ok(()));
}

#[test]
fn the_eight_position_cap_refuses_the_ninth() {
    let (_dir, _store, mut tail, base) = ready();
    let domain = base.store_id;
    for group in 1..=8 {
        stage(&mut tail, domain, group, &[(3, 30)]);
    }
    assert_eq!(tail.rows.len(), 8);
    let ninth = publish(domain, base.sequence + 9, 9, "commitment/10", &[(3, 30)]);
    assert_eq!(tail.push(ninth), Err(Fault::Limit));
    assert_eq!(tail.rows.len(), 8);
}

#[test]
fn a_frame_must_carry_only_real_published_puts_and_one_trailing_root() {
    let (_dir, _store, mut tail, base) = ready();
    let domain = base.store_id;
    let request = publish(domain, base.sequence + 1, 1, "commitment/2", &[(3, 30)]);

    let mut delete = request.clone();
    let anchor = delete
        .mutations
        .iter()
        .position(|entry| entry.entity == "anchor/0")
        .unwrap();
    delete.mutations[anchor].operation = Operation::Delete {
        reason: "gone".into(),
    };
    assert_eq!(tail.push(delete), Err(Fault::Invalid));

    let mut duplicate = request.clone();
    duplicate.mutations.push(put("anchor/0", None, "twice"));
    assert_eq!(tail.push(duplicate), Err(Fault::Invalid));

    let mut unknown = request.clone();
    unknown.mutations.push(put("idle/0", None, "inactive"));
    assert_eq!(tail.push(unknown), Err(Fault::Invalid));

    let mut misplaced = request.clone();
    let root = misplaced.mutations.pop().unwrap();
    misplaced.mutations.insert(0, root);
    assert_eq!(tail.push(misplaced), Err(Fault::Invalid));

    let mut absent = request.clone();
    absent.mutations.pop();
    assert_eq!(tail.push(absent), Err(Fault::Invalid));

    let mut blank = request.clone();
    blank.mutations.last_mut().unwrap().entity = "root".into();
    assert_eq!(tail.push(blank), Err(Fault::Invalid));

    let mut timed = request.clone();
    timed.mutations.last_mut().unwrap().event_time = Some(1);
    assert_eq!(tail.push(timed), Err(Fault::Invalid));

    assert!(tail.rows.is_empty());
    assert_eq!(tail.push(request), Ok(()));
}

#[test]
fn a_pending_version_index_must_name_the_slot_it_rides_in() {
    let (_dir, _store, mut tail, base) = ready();
    let domain = base.store_id;
    let checkpoint = base.sequence + 1;
    let request = publish(domain, checkpoint, 1, "commitment/6", &[(3, 30)]);
    let index = request
        .mutations
        .iter()
        .position(|entry| entry.entity == "version/0/3")
        .unwrap();
    let stamp = |transaction: u64, ordinal: u16| {
        json(&VersionId {
            transaction,
            ordinal,
        })
    };

    let mut skewed = request.clone();
    skewed.mutations[index] = put("version/0/3", Some(30), &stamp(2, 0));
    assert_eq!(tail.push(skewed), Err(Fault::Corrupt));

    let mut ordinal = request.clone();
    ordinal.mutations[index] = put("version/0/3", Some(30), &stamp(1, DOCUMENTS));
    assert_eq!(tail.push(ordinal), Err(Fault::Corrupt));

    let mut timed = request.clone();
    timed.mutations[index] = put("version/0/3", None, &stamp(1, 0));
    assert_eq!(tail.push(timed), Err(Fault::Invalid));

    let mut branch = request.clone();
    branch.mutations[index].entity = "version/x/3".into();
    assert_eq!(tail.push(branch), Err(Fault::Invalid));

    let mut wide = request.clone();
    wide.mutations[index].entity = "version/0/300".into();
    assert_eq!(tail.push(wide), Err(Fault::Invalid));

    let mut shaped = request.clone();
    shaped.mutations[index].entity = "version/0/3/4".into();
    assert_eq!(tail.push(shaped), Err(Fault::Invalid));

    assert!(tail.rows.is_empty());
    assert_eq!(tail.push(request), Ok(()));
}

#[test]
fn only_the_real_catalog_namespaces_and_index_records_are_accepted() {
    let (_dir, _store, mut tail, base) = ready();
    let domain = base.store_id;
    let position = base.sequence + 1;
    let request = publish(domain, position, 1, "commitment/2", &[(3, 30)]);

    let mut block = request.clone();
    block.mutations.push(put("block/0/0/root", None, "{}"));
    assert_eq!(tail.push(block), Err(Fault::Invalid));

    let mut rule = request.clone();
    rule.mutations.push(put("branches/v1/unknown", None, "{}"));
    assert_eq!(tail.push(rule), Err(Fault::Invalid));

    let mut outcome = request.clone();
    outcome
        .mutations
        .push(put("branches/tx/v1/outcome/x", None, "{}"));
    assert_eq!(tail.push(outcome), Err(Fault::Invalid));

    let mut seal = request.clone();
    let index = seal
        .mutations
        .iter()
        .position(|entry| entry.entity.starts_with(SEAL))
        .unwrap();
    let entity = seal.mutations[index].entity.clone();
    seal.mutations[index] = put(&entity, None, "not json");
    assert_eq!(tail.push(seal), Err(Fault::Invalid));

    let mut numbered = request.clone();
    let index = numbered
        .mutations
        .iter()
        .position(|entry| entry.entity.starts_with(SEAL))
        .unwrap();
    numbered.mutations[index].entity = "seal/01".into();
    assert_eq!(tail.push(numbered), Err(Fault::Invalid));

    let mut twice = request.clone();
    twice.mutations.push(put("id/999", None, "1"));
    assert_eq!(tail.push(twice), Err(Fault::Invalid));

    let mut other = request.clone();
    let index = other
        .mutations
        .iter()
        .position(|entry| entry.entity.starts_with(ID))
        .unwrap();
    let entity = other.mutations[index].entity.clone();
    other.mutations[index] = put(&entity, None, "0");
    assert_eq!(tail.push(other), Err(Fault::Invalid));

    let mut durable = request.clone();
    durable
        .mutations
        .push(put("branches/v1/installed", Some(4), "tag"));
    assert_eq!(tail.push(durable), Err(Fault::Invalid));

    assert!(tail.rows.is_empty());
    assert_eq!(tail.push(request), Ok(()));
}

#[test]
fn a_checkpoint_without_entries_still_moves_nothing() {
    let (_dir, _store, mut tail, base) = ready();
    let domain = base.store_id;
    let position = base.sequence + 1;
    let request = publish(domain, position, 1, "commitment/2", &[(3, 30)]);
    let mut empty = CommitRequest {
        request_id: format!("publish/{position}"),
        mutations: vec![put(
            ROOT,
            None,
            &json(&state(domain, position, 0, 1, "commitment/2")),
        )],
    };
    assert_eq!(tail.push(empty.clone()), Ok(()));
    assert_eq!(tail.rows.len(), 1);
    assert_eq!(tail.push(request), Err(Fault::Mismatch));

    empty.request_id = format!("publish/{}", position + 1);
    reroot(&mut empty, |next| {
        next.pin.group = 1;
        next.pin.through = 1;
    });
    assert_eq!(tail.push(empty), Err(Fault::Invalid));
}

#[test]
fn the_control_state_must_be_the_pinned_replicated_batch_profile() {
    let (_dir, _store, mut tail, base) = ready();
    let domain = base.store_id;
    let position = base.sequence + 1;
    let request = publish(domain, position, 1, "commitment/2", &[(3, 30)]);

    let mut foreign = request.clone();
    reroot(&mut foreign, |next| next.pin.domain.0[0] ^= 1);
    assert_eq!(tail.push(foreign), Err(Fault::Scope));

    let mut moved = request.clone();
    reroot(&mut moved, |next| next.pin.checkpoint = position + 1);
    assert_eq!(tail.push(moved), Err(Fault::Invalid));

    let mut frontier = request.clone();
    reroot(&mut frontier, |next| next.arm = Design::Frontier);
    assert_eq!(tail.push(frontier), Err(Fault::Invalid));

    let mut bare = request.clone();
    reroot(&mut bare, |next| next.profile = None);
    assert_eq!(tail.push(bare), Err(Fault::Invalid));

    let mut epoch = request.clone();
    reroot(&mut epoch, |next| next.pin.epoch = 0);
    assert_eq!(tail.push(epoch), Err(Fault::Invalid));

    let mut ready = request.clone();
    reroot(&mut ready, |next| next.phase = Phase::Ready);
    assert_eq!(tail.push(ready), Err(Fault::Invalid));

    let mut split = request.clone();
    reroot(&mut split, |next| next.pin.through = 2);
    assert_eq!(tail.push(split), Err(Fault::Invalid));

    let mut unsealed = request.clone();
    reroot(&mut unsealed, |next| next.pin.commitment = "other".into());
    assert_eq!(tail.push(unsealed), Err(Fault::Invalid));

    assert!(tail.rows.is_empty());
    assert_eq!(tail.push(request), Ok(()));
}

#[test]
fn a_seal_must_bind_the_state_it_leaves_behind() {
    let (_dir, _store, mut tail, base) = ready();
    let domain = base.store_id;
    let request = publish(domain, base.sequence + 1, 1, "commitment/2", &[(3, 30)]);

    for mutate in [
        |next: &mut Seal| next.group = 2,
        |next: &mut Seal| next.first = 0,
        |next: &mut Seal| next.count = 2,
        |next: &mut Seal| next.epoch = 2,
        |next: &mut Seal| next.commitment = "other".into(),
        |next: &mut Seal| next.previous_left = 1,
        |next: &mut Seal| next.arm = Design::Frontier,
    ] {
        let mut broken = request.clone();
        reseal(&mut broken, mutate);
        assert_eq!(tail.push(broken), Err(Fault::Invalid));
    }
    let mut foreign = request.clone();
    reseal(&mut foreign, |next| next.domain.0[1] ^= 1);
    assert_eq!(tail.push(foreign), Err(Fault::Scope));

    assert!(tail.rows.is_empty());
    assert_eq!(tail.push(request), Ok(()));
}

#[test]
fn a_later_position_cannot_change_epoch_skip_or_ghost_a_publish() {
    let (_dir, _store, mut tail, base) = ready();
    let domain = base.store_id;
    stage(&mut tail, domain, 1, &[(3, 30)]);
    let next = base.sequence + 2;
    let held = format!("commitment/{}", next - 1);

    let mut epoch = publish(domain, next, 2, &held, &[(3, 30)]);
    reroot(&mut epoch, |state| state.pin.epoch = 2);
    reseal(&mut epoch, |seal| seal.epoch = 2);
    assert_eq!(tail.push(epoch), Err(Fault::Scope));

    let skip = publish(domain, next, 3, &held, &[(3, 30)]);
    assert_eq!(tail.push(skip), Err(Fault::Invalid));

    let mut ghost = publish(domain, next, 2, "ahead", &[(3, 30)]);
    assert_eq!(tail.push(ghost.clone()), Err(Fault::Invalid));
    reseal(&mut ghost, |seal| seal.previous = held.clone());
    assert_eq!(tail.push(ghost), Ok(()));

    let quiet = publish(domain, next + 1, 2, &held, &[]);
    assert_eq!(tail.push(quiet), Err(Fault::Invalid));

    let mut missing = publish(domain, next + 1, 3, &format!("commitment/{next}"), &[]);
    drop_entity(&mut missing, "seal/3");
    assert_eq!(tail.push(missing), Err(Fault::Invalid));

    let mut unindexed = publish(domain, next + 1, 3, &format!("commitment/{next}"), &[]);
    drop_entity(&mut unindexed, "id/903");
    assert_eq!(tail.push(unindexed), Err(Fault::Invalid));

    assert_eq!(tail.rows.len(), 2);
}
