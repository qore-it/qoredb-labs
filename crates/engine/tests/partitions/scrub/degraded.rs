//! One held coded group: the reachable-group sweep, the explicit return, rebind.
use super::*;
use qoredb::service::ScrubPhase;
use qoredb::{BranchPage, BranchTransaction, Delivery};

const HELD: u8 = 1;
const EMPTY: u8 = 3;

struct Sealed {
    dir: tempfile::TempDir,
    cut: BranchCut,
    inherited: BranchCut,
    delivery: Delivery,
    page: BranchPage<BranchTransaction, u64>,
    originals: Vec<(PathBuf, Vec<u8>)>,
}

/// Seal a full prefix and keep the foreground cuts, then lose one whole pair and
/// every shard of another group while leaving its replacement directories there.
fn sealed(held: u8, empty: u8) -> Sealed {
    let dir = sample(SEALED);
    let root = dir.path();
    let mut server = serve(root, false, TierReadMode::Whole, Some(INTERVAL));
    let mut c = server.client();
    wait_sealed(&mut c, SEALED as u64);
    wait_scrub(&mut c, "a sealed sweep", |state| {
        state.verified_through == SEALED as u64
    });
    let cut = c.pin("main", None).unwrap();
    c.fork("private", &cut).unwrap();
    let inherited = c.pin("private", None).unwrap();
    c.subscribe("consumer", 0).unwrap();
    let delivery = c.poll("consumer", PageLimits::default(), 0).unwrap();
    let page = c.feed(&cut, 0, PageLimits::default()).unwrap();
    assert_eq!(c.commit(&request("w2", mutation(2))).unwrap().sequence, 3);
    let originals = snapshot_group(root, held);
    assert_eq!(
        originals.len(),
        8,
        "a sealed group holds one shard per range"
    );
    server.stop();
    move_group(root, held, true);
    clear_group(root, empty);
    Sealed {
        dir,
        cut,
        inherited,
        delivery,
        page,
        originals,
    }
}

#[test]
fn a_held_group_is_credited_only_after_an_explicit_return() {
    let sealed = sealed(HELD, EMPTY);
    let root = sealed.dir.path();

    // A whole missing pair needs the paused tier, and the scrub still waits.
    assert!(try_serve(root, false, TierReadMode::Whole, Some(INTERVAL)).is_err());
    assert!(
        !root.join("db.sock").exists(),
        "a refused degraded bind left its socket behind"
    );
    let mut server = serve(root, true, TierReadMode::Whole, Some(INTERVAL));
    let mut c = server.client();
    let code = c.tier_code().unwrap();
    assert_eq!(code.available_mask, !(3 << (2 * HELD)));
    assert_eq!(
        (code.shards, code.external_through, code.head),
        (4, SEALED as u64, SEALED as u64)
    );

    let waiting = wait_phase(&mut c, ScrubPhase::Waiting);
    assert_eq!(waiting.interval_ms, Some(INTERVAL));
    assert_eq!(waiting.held_group, Some(HELD));
    assert_eq!(
        (
            waiting.passes,
            waiting.verified_through,
            waiting.verified_ranges
        ),
        (0, 0, 0),
        "a held group credited the prefix"
    );
    assert_cursor(&waiting, SEALED as u64);
    assert_eq!(
        (waiting.target_through, waiting.target_ranges),
        (SEALED as u64, 8)
    );
    assert_eq!((waiting.through, waiting.ranges), (SEALED as u64, 8));
    assert_eq!(
        waiting.work.scanned_ranges, 8,
        "the parked sweep did not cover every range once"
    );
    assert_eq!(waiting.work.pair_rejections, 0);
    assert!(waiting.work.shard_bytes > 0);
    assert!(waiting.work.record_bytes > 0);
    assert!(waiting.work.route_bytes > 0);
    assert!(waiting.work.work_us > 0 && waiting.work.max_work_us <= waiting.work.work_us);

    // The absent group is never touched; the empty one is rebuilt from donors.
    for slot in group_slots(HELD) {
        let work = &waiting.work.members[slot];
        assert_eq!(
            (work.checked, work.read_bytes, work.created),
            (0, 0, 0),
            "held slot {slot} was touched"
        );
    }
    let rebuilt: u64 = group_slots(EMPTY)
        .iter()
        .map(|&slot| waiting.work.members[slot].created)
        .sum();
    let replaced: u64 = group_slots(EMPTY)
        .iter()
        .map(|&slot| waiting.work.members[slot].written_bytes)
        .sum();
    assert_eq!(rebuilt, 8, "the empty group was not rebuilt");
    assert!(replaced > 0, "the rebuilt group was not written");
    assert_eq!(
        group_files(root, EMPTY).len(),
        8,
        "the empty group left shards missing"
    );
    for group in (0..4u8).filter(|group| *group != HELD && *group != EMPTY) {
        for slot in group_slots(group) {
            let work = &waiting.work.members[slot];
            let count = slot_files(&member(root, slot)).len() as u64;
            assert_eq!(work.checked, count, "wrong donor coverage for slot {slot}");
            assert_eq!((work.missing, work.damaged), (0, 0), "donor slot {slot}");
            assert_eq!(work.written_bytes, 0, "donor slot {slot} was rewritten");
        }
    }

    // The foreground keeps serving at its own cuts while the group is held.
    assert_eq!(
        c.feed(&sealed.cut, 0, PageLimits::default()).unwrap().items,
        sealed.page.items
    );
    assert_eq!(
        c.poll("consumer", PageLimits::default(), 0).unwrap(),
        sealed.delivery
    );
    assert_latest(&mut c, &sealed.cut, SEALED);
    assert_latest(&mut c, &sealed.inherited, SEALED);
    assert_eq!(c.commit(&request("w2", mutation(2))).unwrap().sequence, 3);
    assert_same_answer(&mut c, &sealed.cut, "amber", SearchSelector::All, SEALED);
    // Hot growth is published but never enters the parked target.
    assert_eq!(commit(&mut c, SEALED).sequence, SEALED as u64 + 1);
    let parked = c.code_scrub().unwrap();
    assert_eq!(parked.head, SEALED as u64 + 1);
    assert_eq!(
        (parked.target_through, parked.external_through),
        (SEALED as u64, SEALED as u64),
        "a parked sweep targeted an unsealed position"
    );
    assert_eq!(parked.work.scanned_ranges, 8, "a parked sweep kept working");
    assert_eq!(parked.passes, 0);

    // Wrong group, a group that is not held, and any early handback are refused.
    assert!(refused(&mut c, EMPTY), "an intact group was handed back");
    assert!(
        refused(&mut c, (HELD + 1) % 4),
        "a group that is not held was handed back"
    );
    assert!(
        refused(&mut c, HELD),
        "a handback before its directories returned was admitted"
    );
    let still = c.code_scrub().unwrap();
    assert!(same_phase(&still.phase, &ScrubPhase::Waiting));
    assert_eq!((still.passes, still.verified_ranges), (0, 0));

    // Only the returned pair, with both directories back, is verified at all.
    move_group(root, HELD, false);
    assert!(
        refused(&mut c, EMPTY),
        "a return was admitted for another group"
    );
    assert!(
        c.code_scrub_return(HELD).unwrap(),
        "the returned group was refused"
    );
    assert!(
        same_phase(&c.code_scrub().unwrap().phase, &ScrubPhase::Returning),
        "the admitted return did not start"
    );
    assert!(refused(&mut c, HELD), "a repeated handback was admitted");
    let complete = wait_phase(&mut c, ScrubPhase::Complete);
    assert_eq!(complete.held_group, Some(HELD));
    assert_eq!(
        (
            complete.passes,
            complete.verified_through,
            complete.verified_ranges
        ),
        (1, SEALED as u64, 8)
    );
    assert_eq!(
        (complete.target_through, complete.target_ranges),
        (SEALED as u64, 8)
    );
    assert_eq!((complete.through, complete.ranges), (SEALED as u64, 8));
    assert_cursor(&complete, SEALED as u64);
    let checked: u64 = group_slots(HELD)
        .iter()
        .map(|&slot| complete.return_work.members[slot].checked)
        .sum();
    assert_eq!(
        checked, 8,
        "the returned group was not checked range by range"
    );
    assert!(complete.return_work.pair_checks >= 8);
    assert_eq!(complete.return_work.pair_rejections, 0);
    assert!(
        (0..8)
            .any(|slot| slot / 2 != HELD as usize
                && complete.return_work.members[slot].read_bytes > 0),
        "the returned group was not verified with a helper"
    );
    let rewritten: u64 = group_slots(HELD)
        .iter()
        .map(|&slot| {
            complete.return_work.members[slot].written_bytes
                + complete.return_work.members[slot].created
        })
        .sum();
    assert_eq!(rewritten, 0, "an intact returned group was rewritten");
    assert_group_matches(&sealed.originals);
    assert_eq!(group_files(root, HELD).len(), 8);

    // The return was for maintenance only: foreground routing stays degraded.
    assert_eq!(c.tier_code().unwrap().available_mask, !(3 << (2 * HELD)));
    assert_eq!(
        c.audit(&sealed.cut, 0, PageLimits::default())
            .unwrap()
            .transactions,
        SEALED
    );
    let later = c.code_scrub().unwrap();
    assert!(same_phase(&later.phase, &ScrubPhase::Complete));
    assert_eq!(
        (later.passes, later.verified_ranges),
        (1, 8),
        "a completed return kept sweeping"
    );
    server.stop();

    // A normal rebind reuses the returned directories and credits nothing old.
    let mut rebound = serve(root, false, TierReadMode::Whole, Some(INTERVAL));
    let mut c = rebound.client();
    assert_eq!(
        c.tier_code().unwrap().available_mask,
        255,
        "the returned directories were not reused"
    );
    let fresh = c.code_scrub().unwrap();
    assert_eq!(
        (
            fresh.held_group,
            fresh.verified_through,
            fresh.verified_ranges,
            fresh.passes
        ),
        (None, 0, 0, 0),
        "a rebind carried the returned group's credit forward"
    );
    let swept = wait_scrub(&mut c, "a full sweep after the rebind", |state| {
        state.verified_through == SEALED as u64
    });
    assert_clean_sweep(root, &swept, SEALED as u64, INTERVAL);
    assert_eq!(
        written(&swept),
        0,
        "the rebound service rewrote a verified shard"
    );
    rebound.stop();
}

#[test]
fn a_damaged_return_is_repaired_before_the_sweep_completes() {
    let held = 2u8;
    let sealed = sealed(held, 0);
    let root = sealed.dir.path();
    // The pair comes back with one shard absent and one shard altered.
    let mut files = shards(root, held, offline);
    let (_, missing) = files.remove(0);
    let (_, altered) = files.pop().unwrap();
    let altered_bytes = fs::read(&altered).unwrap();
    fs::remove_file(&missing).unwrap();
    let mut wrong = altered_bytes.clone();
    *wrong.last_mut().unwrap() ^= 0xff;
    fs::write(&altered, &wrong).unwrap();

    let mut server = serve(root, true, TierReadMode::Whole, Some(INTERVAL));
    let mut c = server.client();
    let waiting = wait_phase(&mut c, ScrubPhase::Waiting);
    assert_eq!(waiting.held_group, Some(held));
    assert_eq!(
        group_files(root, 0).len(),
        8,
        "the empty group was not rebuilt first"
    );

    move_group(root, held, false);
    assert!(
        c.code_scrub_return(held).unwrap(),
        "the damaged group was not admitted"
    );
    let complete = wait_phase(&mut c, ScrubPhase::Complete);
    assert_group_matches(&sealed.originals);
    assert_eq!(group_files(root, held).len(), 8);
    let (created, repaired) = group_slots(held).iter().fold((0, 0), |sum, &slot| {
        (
            sum.0 + complete.return_work.members[slot].created,
            sum.1 + complete.return_work.members[slot].repaired,
        )
    });
    assert_eq!(
        (created, repaired),
        (1, 1),
        "the damaged returned group was not repaired in place"
    );
    assert!(
        complete.return_work.pair_rejections >= 1,
        "a rejected shard read was not counted"
    );
    assert_eq!(
        (complete.passes, complete.verified_ranges),
        (1, 8),
        "a repaired return was not credited"
    );
    server.stop();
}

#[test]
fn a_prefix_without_two_reachable_groups_is_never_served() {
    let dir = sample(SEALED);
    let root = dir.path();
    let mut server = serve(root, false, TierReadMode::Whole, None);
    let mut c = server.client();
    wait_sealed(&mut c, SEALED as u64);
    server.stop();
    // One pair absent and the only other reachable group has no shards at all:
    // no two helpers can verify or rebuild any sealed range.
    move_group(root, 1, true);
    clear_group(root, 2);
    clear_group(root, 3);

    // The store itself refuses to open, so nothing is served and nothing is credited.
    let socket = root.join("db.sock");
    assert!(
        build(root, true, TierReadMode::Whole, None).is_err(),
        "a coded store opened with one reachable group"
    );
    assert!(!socket.exists(), "a refused open left its socket behind");
    assert!(
        build(root, true, TierReadMode::Whole, Some(INTERVAL)).is_err(),
        "the scrub bound a prefix it could not verify"
    );
    assert!(!socket.exists());
}

#[test]
fn a_range_without_two_pieces_is_never_served() {
    let dir = sample(SEALED);
    let root = dir.path();
    let mut sealing = serve(root, false, TierReadMode::Whole, None);
    let mut c = sealing.client();
    wait_sealed(&mut c, SEALED as u64);
    sealing.stop();

    let socket = root.join("db.sock");
    let (exited, stopped) = std::sync::mpsc::channel();
    let thread = {
        let server = build(root, false, TierReadMode::Whole, None).unwrap();
        thread::spawn(move || {
            let result = server.run();
            let _ = exited.send(());
            result
        })
    };
    let mut c = Client::connect_with_timeout(&socket, Duration::from_secs(10)).unwrap();
    let cut = c.pin("main", None).unwrap();
    assert_eq!(
        c.feed(&cut, 0, PageLimits::default()).unwrap().items.len(),
        SEALED
    );
    // Keep one shard of one range and lose its three partners in place.
    let name = group_files(root, 0)[0].file_name().unwrap().to_owned();
    for group in 1..4u8 {
        let partners: Vec<_> = group_slots(group)
            .map(|slot| member(root, slot).join(&name))
            .into_iter()
            .filter(|p| p.exists())
            .collect();
        assert_eq!(partners.len(), 1, "expected one partner in group {group}");
        fs::remove_file(&partners[0]).unwrap();
    }

    // The sealed prefix can no longer be decoded as a whole, so it is refused.
    assert!(
        c.feed(&cut, 0, PageLimits::default()).is_err(),
        "an unverifiable sealed range was served"
    );
    let halted = stopped.recv_timeout(Duration::from_secs(5)).is_ok();
    if !halted {
        let _ = Client::connect_with_timeout(&socket, Duration::from_secs(3))
            .and_then(|mut client| client.shutdown());
    }
    let outcome = thread.join().expect("server thread panicked");
    assert!(
        !halted || outcome.is_err(),
        "a binding that served an unverifiable prefix exited cleanly"
    );
}
