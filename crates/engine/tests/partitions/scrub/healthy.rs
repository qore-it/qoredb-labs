//! A healthy coded prefix: repeating sweeps, growth and in-place shard healing.
use super::*;
use qoredb::service::ScrubPhase;

#[test]
fn sweeps_follow_growth_and_heal_damaged_shards_while_serving() {
    let dir = sample(SEALED);
    let root = dir.path();
    let mut server = serve(root, false, TierReadMode::Whole, Some(INTERVAL));
    let mut c = server.client();
    wait_sealed(&mut c, SEALED as u64);
    let code = c.tier_code().unwrap();
    assert!(code.enabled);
    assert_eq!((code.shards, code.available_mask), (4, 255));

    // The foreground keeps its own pinned history, branch, feed and delivery.
    let cut = c.pin("main", None).unwrap();
    c.fork("private", &cut).unwrap();
    let inherited = c.pin("private", None).unwrap();
    c.subscribe("consumer", 0).unwrap();
    let limits = PageLimits {
        rows: 5,
        ..Default::default()
    };
    let delivery = c.poll("consumer", limits, 0).unwrap();
    let page = c.feed(&cut, 0, limits).unwrap();
    let audited = c.audit(&cut, 0, PageLimits::default()).unwrap();

    let first = wait_scrub(&mut c, "the first full sweep", |state| {
        state.passes >= 1 && state.verified_through == SEALED as u64
    });
    assert_clean_sweep(root, &first, SEALED as u64, INTERVAL);
    assert_eq!(first.store_id, code.store_id);
    assert_eq!((first.head, first.external_ranges), (SEALED as u64, 8));
    assert_eq!(first.external_bytes, code.external_bytes);
    assert_eq!(
        (first.target_through, first.target_ranges),
        (SEALED as u64, 8)
    );
    assert_eq!(first.verified_ranges, 8);
    assert!(
        first.work.scanned_ranges >= 8,
        "the first sweep skipped a sealed range"
    );

    // A fixed target is swept again without writing anything.
    let repeated = wait_scrub(&mut c, "a repeated sweep", |state| {
        state.passes > first.passes && state.work.scanned_ranges >= first.work.scanned_ranges + 8
    });
    assert_eq!(repeated.verified_through, SEALED as u64);
    assert_eq!(
        written(&repeated),
        written(&first),
        "a repeated healthy sweep wrote a shard"
    );

    let (lost_slot, lost) = shards(root, 0, member).remove(0);
    let (altered_slot, altered) = shards(root, 2, member).pop().unwrap();
    let lost_bytes = fs::read(&lost).unwrap();
    let altered_bytes = fs::read(&altered).unwrap();

    // Growth extends the fixed target without starving the older prefix.
    for index in SEALED..40 {
        commit(&mut c, index);
    }
    wait_sealed(&mut c, 40);
    let grown = wait_scrub(&mut c, "a sweep of the grown prefix", |state| {
        state.verified_through == 40
    });
    assert_clean_sweep(root, &grown, 40, INTERVAL);
    assert_eq!((grown.target_through, grown.target_ranges), (40, 10));
    assert!(
        grown.work.scanned_ranges >= 18,
        "the grown sweep skipped the older prefix: {} ranges",
        grown.work.scanned_ranges
    );

    // Every foreground surface still answers at its own cut.
    assert_eq!(c.feed(&cut, 0, limits).unwrap().items, page.items);
    assert_eq!(c.poll("consumer", limits, 0).unwrap(), delivery);
    assert_latest(&mut c, &cut, SEALED);
    assert_latest(&mut c, &inherited, SEALED);
    assert_eq!(
        c.audit(&cut, 0, PageLimits::default()).unwrap().events,
        audited.events
    );
    assert_eq!(c.commit(&request("w2", mutation(2))).unwrap().sequence, 3);
    assert_same_answer(&mut c, &cut, "amber", SearchSelector::All, SEALED);
    let mut guard = c.begin_transaction("guard").unwrap();
    guard
        .require(Condition::Absent {
            entity: "doc/idle".into(),
        })
        .unwrap();
    guard.write(put("doc/idle", "first", 500)).unwrap();
    assert_eq!(guard.commit().unwrap().status, TransactionStatus::Committed);

    // Inject behind the cursor, never into the range undergoing identity checks.
    let mut wrong = altered_bytes.clone();
    *wrong.last_mut().unwrap() ^= 0xff;
    let past = wait_scrub(&mut c, "the old prefix on the grown sweep", |state| {
        state.target_through == 40 && state.through == SEALED as u64
    });
    fs::remove_file(&lost).unwrap();
    fs::write(&altered, &wrong).unwrap();
    assert_eq!(
        c.code_scrub().unwrap().passes,
        past.passes,
        "fault crossed a sweep boundary"
    );

    let healed = wait_scrub(&mut c, "the lost and the changed shard", |state| {
        state.work.members[lost_slot].created >= 1 && state.work.members[altered_slot].repaired >= 1
    });
    assert!(healed.passes > past.passes);
    assert_eq!(
        fs::read(&lost).unwrap(),
        lost_bytes,
        "the lost shard was not restored"
    );
    assert_eq!(
        fs::read(&altered).unwrap(),
        altered_bytes,
        "the changed shard was not restored"
    );
    let (created, repaired) = (
        healed.work.members[lost_slot].created,
        healed.work.members[altered_slot].repaired,
    );

    // Once repaired, a healthy sweep writes nothing and rejects nothing.
    let settled = wait_scrub(&mut c, "two sweeps after the repair", |state| {
        state.passes >= healed.passes + 2
    });
    let quiet = wait_scrub(&mut c, "one more healthy sweep", |state| {
        state.passes > settled.passes
    });
    assert_eq!(
        written(&quiet),
        written(&settled),
        "a healthy sweep rewrote a shard"
    );
    assert_eq!(
        quiet.work.pair_rejections, settled.work.pair_rejections,
        "a repaired prefix rejected a pair again"
    );
    assert_eq!(
        (
            quiet.work.members[lost_slot].created,
            quiet.work.members[altered_slot].repaired
        ),
        (created, repaired)
    );
    assert_eq!(quiet.verified_through, 40);
    assert_eq!(c.tier_code().unwrap().available_mask, 255);
    assert_eq!(
        c.audit(&cut, 0, PageLimits::default())
            .unwrap()
            .transactions,
        SEALED
    );
    server.stop();
}

#[test]
fn a_restart_between_steps_carries_no_verification_credit() {
    let dir = sample(SEALED);
    let root = dir.path();
    // Slow enough that a whole sweep cannot finish before the first status.
    let mut server = serve(root, false, TierReadMode::Whole, Some(60));
    let mut c = server.client();
    wait_sealed(&mut c, SEALED as u64);
    let cut = c.pin("main", None).unwrap();
    let latest = point(&mut c, &cut, &entity(3), Selector::Latest);
    let done = wait_scrub(&mut c, "one full sweep", |state| {
        state.passes >= 1 && state.verified_through == SEALED as u64
    });
    assert_clean_sweep(root, &done, SEALED as u64, 60);
    // Stop between the ranges of a later sweep, never after a finished one.
    let running = wait_scrub(&mut c, "a sweep in progress", |state| {
        state.through > 0 && state.through < state.target_through
    });
    assert!(same_phase(&running.phase, &ScrubPhase::Scanning));
    server.stop();

    // The new process credits only what it checks itself.
    let mut restarted = serve(root, false, TierReadMode::Whole, Some(60));
    let mut c = restarted.client();
    let fresh = c.code_scrub().unwrap();
    assert_eq!(fresh.interval_ms, Some(60));
    assert_eq!(fresh.external_through, SEALED as u64);
    assert_eq!(
        (fresh.passes, fresh.verified_through, fresh.verified_ranges),
        (0, 0, 0),
        "a restart carried verification credit forward"
    );
    assert_eq!(fresh.held_group, None);
    assert!(
        same_phase(&fresh.phase, &ScrubPhase::Scanning),
        "a restart resumed in {}",
        phase_name(&fresh.phase)
    );
    // Reads are verified again rather than assumed from the earlier binding.
    assert_eq!(point(&mut c, &cut, &entity(3), Selector::Latest), latest);

    let again = wait_scrub(&mut c, "a full sweep after the restart", |state| {
        state.verified_through == SEALED as u64
    });
    assert_clean_sweep(root, &again, SEALED as u64, 60);
    assert_eq!(
        written(&again),
        0,
        "an intact prefix was rewritten after the restart"
    );
    restarted.stop();
}
