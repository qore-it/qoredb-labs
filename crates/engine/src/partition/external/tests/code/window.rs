use super::*;
use crate::CodePlacement;
use sha2::{Digest, Sha256};

fn staged(root: &Path, mode: CodePlacement, count: u64) -> Store {
    let mut db = open(root, TierReadMode::Frame)
        .unwrap()
        .with_code_placement(mode)
        .unwrap();
    for n in 6..=count + 2 {
        db.commit(&row(n)).unwrap();
    }
    for _ in 2..count {
        Batch::prepare(&db, 1, 0)
            .unwrap()
            .unwrap()
            .install(&mut db)
            .unwrap();
    }
    db
}

#[test]
fn length_hints_are_cold_after_restart_and_do_not_publish_a_future_range() {
    let (dir, _) = setup(RecoveryMode::Scan);
    let root = dir.path();
    let mut db = staged(root, CodePlacement::Window, 12);
    let before = db.db.begin_read().unwrap();
    let previous = Frames::open(&before, db.tier.as_ref()).unwrap();
    let packs = before.open_table(PACKS).unwrap();
    let lengths = packs
        .iter()
        .unwrap()
        .map(|v| v.unwrap().1.value().len() as u64)
        .collect::<Vec<_>>();
    let first = transfer(&db);
    let peek = first.window_work();
    assert_eq!((peek.loaded, peek.backlog, peek.visible), (8, 12, 9));
    assert_eq!(peek.bytes, lengths[1..9].iter().sum::<u64>());
    let stale = transfer(&db);
    assert_eq!(db.code_placement().unwrap().external_ranges, 0);
    db.commit(&row(15)).unwrap();
    Batch::prepare(&db, 1, 0)
        .unwrap()
        .unwrap()
        .install(&mut db)
        .unwrap();
    first.install(&mut db).unwrap();
    assert!(matches!(stale.install(&mut db), Err(Error::Invalid(_))));
    let second = Transfer::prepare_with(&db, peek.next).unwrap().unwrap();
    let next = second.window_work();
    assert_eq!((next.loaded, next.backlog, next.visible), (1, 12, 9));
    assert_eq!(next.bytes, lengths[9]);
    assert_eq!(db.code_placement().unwrap().external_ranges, 1);
    for n in 1..=14 {
        let new = db.db.begin_read().unwrap();
        let frames = Frames::open(&new, db.tier.as_ref()).unwrap();
        assert_eq!(
            previous.sparse(n).unwrap().value(),
            frames.sparse(n).unwrap().value()
        );
    }
    let expected = second.staged.locator;
    drop((second, previous, packs, before, db));
    let mut db = open(root, TierReadMode::Frame).unwrap();
    let cold = transfer(&db);
    assert!(cold.staged.locator == expected);
    assert_eq!(cold.window_work().loaded, 8);
    cold.install(&mut db).unwrap();
    assert!(matches!(
        Transfer::prepare_with(&db, peek.next),
        Err(Error::Corrupt(_))
    ));
}

#[test]
fn sealed_growth_between_preparation_and_publish_does_not_change_the_recorded_horizon() {
    let (dir, _) = setup(RecoveryMode::Scan);
    let mut db = staged(dir.path(), CodePlacement::Window, 4);
    let initial = transfer(&db);
    let summary = initial.window_work();
    assert_eq!((summary.loaded, summary.visible), (3, 4));
    for i in 7..=18 {
        db.commit(&row(i)).unwrap();
    }
    for _ in 7..=18 {
        Batch::prepare(&db, 1, 0)
            .unwrap()
            .unwrap()
            .install(&mut db)
            .unwrap();
    }
    initial.install(&mut db).unwrap();
    let next = Transfer::prepare_with(&db, summary.next).unwrap().unwrap();
    assert_eq!(
        (next.window_work().visible, next.window_work().loaded),
        (9, 6)
    );
    next.install(&mut db).unwrap();
    while let Some(t) = Transfer::prepare(&db).unwrap() {
        t.install(&mut db).unwrap();
    }
    let pin = db.pin(None).unwrap();
    assert_eq!(
        db.audit_page(pin, 0, Default::default())
            .unwrap()
            .transactions,
        18
    );
    assert_eq!(db.code_placement().unwrap().external_ranges, 16);
    assert_eq!(db.commit(&row(2)).unwrap().sequence, 2);
}

#[test]
fn online_and_window_contain_every_transfer_crash_boundary() {
    if let Some(root) = std::env::var_os("QDB_WINDOW_CRASH") {
        let point = std::env::var("QDB_WINDOW_BOUNDARY")
            .unwrap()
            .parse::<u8>()
            .unwrap();
        let mut db = open(Path::new(&root), TierReadMode::Frame).unwrap();
        if point <= 4 {
            crate::tier::arm_pool(usize::from(point));
        } else {
            ABORT.set(point - 4);
        }
        transfer(&db).install(&mut db).unwrap();
        panic!("missed placement boundary");
    }
    for recovery in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for mode in [CodePlacement::Online, CodePlacement::Window] {
            for at in 1..=7 {
                let (dir, _) = setup(recovery);
                let root = dir.path();
                let mut db = staged(root, mode, 10);
                transfer(&db).install(&mut db).unwrap();
                let previous = db.code_placement().unwrap();
                drop(db);
                let child=Command::new(std::env::current_exe().unwrap())
                    .args(["--exact","partition::external::tests::code::window::online_and_window_contain_every_transfer_crash_boundary"])
                    .env("QDB_WINDOW_CRASH",root).env("QDB_WINDOW_BOUNDARY",at.to_string()).output().unwrap();
                assert_eq!(child.status.signal(), Some(6), "{child:?}");
                let mut db = open(root, TierReadMode::Frame).unwrap();
                if at < 7 {
                    assert_eq!(db.code_placement().unwrap(), previous);
                    transfer(&db).install(&mut db).unwrap();
                    assert_eq!(db.tier_code().unwrap().reused, at.min(4));
                }
                let state = db.code_placement().unwrap();
                assert_eq!(
                    (
                        state.mode,
                        state.external_through,
                        state.external_ranges,
                        state.marker_bytes
                    ),
                    (mode, 4, 2, 172)
                );
                assert_eq!(db.frame_index().unwrap().through, 4);
                assert_eq!(
                    db.audit_page(db.pin(None).unwrap(), 0, Default::default())
                        .unwrap()
                        .transactions,
                    12
                );
                assert_eq!(point(&db, 3).unwrap(), "original 3");
            }
        }
    }
}

#[test]
fn width_or_mask_tampering_is_not_an_alternative_read_route() {
    for mode in [CodePlacement::Online, CodePlacement::Window] {
        let (dir, _) = setup(RecoveryMode::Scan);
        let mut db = staged(dir.path(), mode, 6);
        let first = transfer(&db);
        let loc = first.staged.locator;
        let mut raw = loc.encode();
        assert!(Locator::decode(&raw).unwrap() == loc);
        assert_eq!(
            raw[4] >> 4,
            if mode == CodePlacement::Window { 5 } else { 0 }
        );
        raw[4] ^= 1;
        assert!(Locator::decode(&raw).is_err());
        raw[4] = if mode == CodePlacement::Window {
            0x90
        } else {
            0x10
        };
        let digest = Sha256::digest(&raw[..44]);
        raw[44..].copy_from_slice(&digest);
        assert!(Locator::decode(&raw).is_err());
        first.install(&mut db).unwrap();
        let tx = db.begin_write().unwrap();
        {
            let mut meta = tx.open_table(METADATA).unwrap();
            let mut bytes = meta.get(LAYOUT_KEY).unwrap().unwrap().value().to_vec();
            bytes[110] ^= 1;
            meta.insert(LAYOUT_KEY, bytes.as_slice()).unwrap();
        }
        tx.commit().unwrap();
        assert!(matches!(db.code_placement(), Err(Error::Corrupt(_))));
        assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
    }
}

#[test]
fn a_rechecksummed_locator_cannot_rewrite_the_known_sealed_prefix() {
    let (dir, _) = setup(RecoveryMode::Scan);
    let mut db = staged(dir.path(), CodePlacement::Window, 10)
        .with_tier_reads(TierReadMode::Whole)
        .unwrap();
    transfer(&db).install(&mut db).unwrap();
    let second = transfer(&db);
    let mut loc = second.staged.locator;
    let key = second.end.through;
    second.install(&mut db).unwrap();
    let (mode, selection) = loc.route.unwrap();
    assert_eq!(selection >> 4, 8);
    loc.route = Some((mode, selection & 15));
    let tx = db.begin_write().unwrap();
    tx.open_table(PACKS)
        .unwrap()
        .insert(key, loc.encode().as_slice())
        .unwrap();
    tx.commit().unwrap();
    assert_eq!(point(&db, 3).unwrap(), "original 3");
    let cut = db.pin(None).unwrap();
    assert!(matches!(
        db.audit_page(cut, 0, Default::default()),
        Err(Error::Corrupt("coded horizon moved backwards"))
    ));
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
}

#[test]
fn an_in_range_mask_with_a_valid_checksum_must_replay_the_same_choice() {
    for mode in [CodePlacement::Online, CodePlacement::Window] {
        let (dir, _) = setup(RecoveryMode::Scan);
        let mut db = staged(dir.path(), mode, 5);
        let first = transfer(&db);
        let mut loc = first.staged.locator;
        let key = first.end.through;
        first.install(&mut db).unwrap();
        let read = db.db.begin_read().unwrap();
        let packs = read.open_table(PACKS).unwrap();
        let routes = marker(&read.open_table(METADATA).unwrap())
            .unwrap()
            .unwrap();
        let empty = routes.placement.unwrap().replay_start();
        let verify = |loc| {
            let mut replay = crate::partition::placement::Replay::new(empty, 0);
            replay.visit(loc)?;
            replay.finish(key, &packs, &routes)
        };
        assert_eq!(Some(verify(loc).unwrap().0), routes.placement);
        loc.route.as_mut().unwrap().1 ^= 1;
        let wrong = Locator::decode(&loc.encode()).unwrap();
        assert!(matches!(
            verify(wrong),
            Err(Error::Corrupt("unexpected coded assignment during audit"))
        ));
    }
}

#[test]
fn every_audit_cut_uses_only_the_unseen_suffix_of_the_last_horizon() {
    for mode in [CodePlacement::Online, CodePlacement::Window] {
        let (dir, _) = setup(RecoveryMode::Scan);
        let mut db = staged(dir.path(), mode, 19);
        for count in 1usize..=19 {
            transfer(&db).install(&mut db).unwrap();
            let read = db.db.begin_read().unwrap();
            let frames = Frames::open(&read, db.tier.as_ref()).unwrap();
            let cold = frames.cold.as_ref().unwrap();
            for through in 1u64..=21 {
                let walked = match through {
                    1 | 2 => 1,
                    3 | 4 => 2,
                    _ => through as usize - 2,
                }
                .min(count);
                let want = (19 - walked).min(mode.limit() as usize - 1);
                assert_eq!(
                    cold.audit(0, through).unwrap(),
                    want,
                    "at range {count}, cut {through}"
                );
            }
        }
        let audit = db
            .audit_page(db.pin(None).unwrap(), 0, Default::default())
            .unwrap();
        assert_eq!(audit.transactions, 21);
    }
}

#[test]
fn replay_accounts_for_local_preview_and_external_growth_before_a_partial_cut() {
    let (dir, _) = setup(RecoveryMode::Scan);
    let mut db = staged(dir.path(), CodePlacement::Window, 12);
    let mut replay = crate::partition::CodeReplay::default();
    assert!(matches!(replay.page(&db, 0, 1), Err(Error::Invalid(_))));
    for _ in 0..3 {
        transfer(&db).install(&mut db).unwrap();
    }
    let read = db.db.begin_read().unwrap();
    let packs = read.open_table(PACKS).unwrap();
    let hints = packs
        .range(6..)
        .unwrap()
        .take(8)
        .map(|r| r.unwrap().1.value().len() as u64)
        .collect::<Vec<_>>();
    let local = replay.page(&db, 0, 3).unwrap();
    assert_eq!(
        (local.lookahead_ranges, local.lookahead_bytes),
        (8, hints.iter().sum())
    );
    let start = replay.page(&db, 0, 1).unwrap();
    assert_eq!((start.pending_ranges, start.next), (1, Some(2)));
    transfer(&db).install(&mut db).unwrap();
    let partial = replay.page(&db, 2, 8).unwrap();
    assert_eq!(
        (
            partial.external_through,
            partial.checked_ranges,
            partial.next
        ),
        (5, 3, None)
    );
    assert_eq!(
        partial.lookahead_bytes,
        152 + hints[1..].iter().sum::<u64>()
    );
}
