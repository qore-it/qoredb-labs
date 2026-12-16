//! Interrupted growth, replacement rebuild and portable backup.
use super::*;
use crate::support::*;
use qoredb::CodeRepairOptions;
use qoredb::backup::{BackupOptions, backup_code, restore};
use qoredb::{CodePlacement, TierReadMode};

/// A prefix interrupted between ranges resumes the documented bucket series,
/// and offline recovery keeps the persisted policy.
#[test]
fn interrupted_growth_resumes_the_partial_coded_prefix() {
    let dir = sample(24);
    let root = dir.path();
    let mut server = serve(root, Setup::of(CodePlacement::Cycle, TierReadMode::Whole)).unwrap();
    let mut c = server.client();
    ready(&mut c, 24);
    assert_eq!(physical(root).rows(), [1, 1, 1, 1, 1, 1, 0, 0]);
    server.stop();

    // Stop sealing with a grown head: four committed positions stay hot.
    let mut paused = serve(
        root,
        Setup::of(CodePlacement::Cycle, TierReadMode::Whole).paused(),
    )
    .unwrap();
    let mut c = paused.client();
    for index in 24..32 {
        commit(&mut c, index);
    }
    let state = c.tier_code().unwrap();
    assert_eq!((state.head, state.external_through), (32, 24));
    paused.stop();

    // Recovery continues at bucket six instead of restarting the series.
    let mut resumed = serve(root, Setup::inherited(TierReadMode::Whole)).unwrap();
    let mut c = resumed.client();
    ready(&mut c, 32);
    let p = placement(&mut c);
    assert_eq!((p.mode, p.through, p.ranges), (CodePlacement::Cycle, 32, 8));
    assert_eq!(p.marker, 108);
    let layout = physical(root);
    assert_eq!(layout.rows(), [1; SLOTS], "buckets six and seven completed");
    layout.pairwise();
    assert_eq!(c.tier_code().unwrap().created, 8, "only the two new ranges");
    let head = c.pin("main", None).unwrap();
    assert_latest(&mut c, &head, 32);
    resumed.stop();

    // The offline handle keeps the same policy after recovery.
    let store = open(root, None).unwrap();
    let offline = status(store.code_placement().unwrap());
    assert_eq!(
        (offline.mode, offline.marker, offline.through),
        (CodePlacement::Cycle, 108, 32)
    );
    assert_eq!(offline.buckets, p.buckets);
}

/// Replacing one slot directory and rebuilding its group restores the exact
/// planned positions of the least-loaded rows.
#[test]
fn a_replaced_slot_rebuilds_the_planned_positions() {
    let dir = sample(32);
    let root = dir.path();
    let (db, code) = (root.join("db"), root.join("code"));
    let mut server = serve(
        root,
        Setup::of(CodePlacement::Balanced, TierReadMode::Whole),
    )
    .unwrap();
    let mut c = server.client();
    ready(&mut c, 32);
    let sealed = placement(&mut c);
    let cut = c.pin("main", None).unwrap();
    let expected = answers(&mut c, &cut);
    let files = scan(root);
    let written = physical(root);
    let replaced = written.counts[6];
    server.stop();

    replace_slot(root, 6);
    let mut degraded = serve(
        root,
        Setup::of(CodePlacement::Balanced, TierReadMode::Whole).paused(),
    )
    .unwrap();
    let mut c = degraded.client();
    let state = c.tier_code().unwrap();
    assert_eq!(
        state.available_mask, 255,
        "a fresh directory is still attached"
    );
    assert_eq!(
        answers(&mut c, &cut),
        expected,
        "a replaced slot changed answers"
    );
    degraded.stop();

    let mut after = 0;
    let mut pages = 0;
    let mut created = 0;
    loop {
        let request = CodeRepairOptions {
            after,
            ranges: 2,
            group: Some(3),
            withhold: None,
            source_dir: None,
        };
        let report = Store::repair_code(&db, StoreOptions::default(), &code, request).unwrap();
        assert_eq!(report.group, Some(3));
        assert_eq!(
            (report.head, report.external_through, report.external_ranges),
            (32, 32, 8)
        );
        assert_eq!(report.external_bytes, sealed.bytes);
        assert_eq!(report.pair_rejections, 0);
        assert_eq!(report.members[7].created, 0, "the verified sibling is kept");
        created += report.members[6].created;
        let Some(next) = report.next else { break };
        assert!(next > after);
        after = next;
        pages += 1;
        assert!(pages <= 8);
    }
    assert_eq!(
        created, replaced,
        "the replaced slot rebuilt its planned files"
    );
    assert_eq!(scan(root), files, "rebuild restored the exact positions");

    let mut resumed = serve(root, Setup::inherited(TierReadMode::Whole)).unwrap();
    let mut c = resumed.client();
    let state = c.tier_code().unwrap();
    assert_eq!((state.available_mask, state.created), (255, 0));
    let p = placement(&mut c);
    assert_eq!(
        (p.mode, p.buckets, p.slots),
        (CodePlacement::Balanced, sealed.buckets, sealed.slots)
    );
    assert_eq!(answers(&mut c, &cut), expected);
    resumed.stop();
}

/// A portable package reads a coded policy it is never told about, and the
/// restored copy answers the same history.
#[test]
fn portable_backup_inherits_the_coded_policy() {
    let dir = sample(32);
    let root = dir.path();
    let (db, code) = (root.join("db"), root.join("code"));
    let mut server = serve(root, Setup::of(CodePlacement::Cycle, TierReadMode::Whole)).unwrap();
    let mut c = server.client();
    ready(&mut c, 32);
    let cut = c.pin("main", None).unwrap();
    let expected = answers(&mut c, &cut);
    let sealed = placement(&mut c);
    server.stop();

    // Two pairs may be offline; the portable copy still verified every range.
    let offline = 0b1100_0011;
    move_members(root, offline, true);
    let package = root.join("portable");
    move_members(root, 0b0001_0000, true);
    assert!(Store::open_code(&db, StoreOptions::default(), &code).is_err());
    move_members(root, 0b0001_0000, false);
    let options = BackupOptions::default();
    let report = backup_code(&db, &package, options, &code).unwrap();
    assert_eq!(
        (report.store.store_id, report.store.head),
        (sealed.store, 32),
        "the package carried the sealed history"
    );

    let restored = root.join("detached");
    restore(&package, &restored, options).unwrap();
    let mut copy = Running::legacy(&root.join("copy.sock"), &restored, Legacy::Bind);
    let mut reader = copy.client();
    let state = reader.tier_code().unwrap();
    assert!(!state.enabled);
    assert_eq!((state.external_through, state.available_mask), (0, 0));
    let restored_cut = reader.pin("main", None).unwrap();
    assert_eq!(answers(&mut reader, &restored_cut), expected);
    assert_eq!(
        reader.commit(&request("w3", mutation(3))).unwrap().sequence,
        4
    );
    copy.stop();
    move_members(root, offline, false);
}
