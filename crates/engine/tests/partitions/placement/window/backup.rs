//! Degraded serving and a portable backup of an uneven, window-placed history.
use super::support::*;
use crate::placement::support::{answers, move_members, placement, ready, scan, skew};
use crate::support::*;
use qoredb::CodePlacement;
use qoredb::backup::{BackupOptions, backup_code, restore};

/// Real ranges of unequal length, two whole groups offline, a rebind and a
/// portable package: the mask on disk stays the authority and every answer keeps
/// its exact bytes.
#[test]
fn unequal_ranges_survive_a_two_group_outage_and_a_portable_backup() {
    let dir = skew(256);
    let root = dir.path();
    let snapshot = copy(root);
    let sizes = lengths(snapshot.path(), 256);
    assert_eq!(sizes.len(), 64);

    let mut server = bind(root, Open::of(CodePlacement::Window)).unwrap();
    let mut c = server.client();
    ready(&mut c, 256);
    let sealed = placement(&mut c);
    assert_eq!(
        (sealed.mode, sealed.through, sealed.ranges),
        (CodePlacement::Window, 256, 64)
    );
    assert_eq!((sealed.durable, sealed.marker), (true, 172));
    let loads = checked(&sealed, root);
    assert_eq!(sealed.odd, sizes.odd(), "odd_ranges counts odd objects");
    sizes.check(root);
    assert_eq!(
        2 * loads.iter().sum::<u64>(),
        sealed.bytes + sealed.odd,
        "uneven originals still land in exactly two half pieces"
    );
    let w = c.code_window().unwrap();
    assert_eq!((w.decisions, w.limit), (64, 9));
    assert!(
        w.max_visible <= w.limit && w.last_visible == 1,
        "a decision never exceeds the window limit"
    );
    let cut = c.pin("main", None).unwrap();
    let expected = answers(&mut c, &cut);
    let files = scan(root);
    server.stop();

    // Two whole groups offline: an active sealer refuses, a paused bind serves.
    let lost = 0b1100_1100;
    move_members(root, lost, true);
    assert!(
        bind(root, Open::of(CodePlacement::Window)).is_err(),
        "a coded transfer needs all eight slots"
    );
    let mut degraded = bind(root, Open::of(CodePlacement::Window).stopped()).unwrap();
    let mut c = degraded.client();
    let state = c.tier_code().unwrap();
    assert_eq!(state.available_mask, !lost);
    assert_eq!(answers(&mut c, &cut), expected, "degraded answers changed");
    let p = placement(&mut c);
    assert_eq!(
        (p.mode, p.mask, p.through, p.ranges),
        (CodePlacement::Window, Some(loads), 256, 64),
        "the committed mask is still the authority"
    );
    let window = c.code_window().unwrap();
    assert_eq!(
        (window.decisions, window.preview_ranges, window.last_mask),
        (0, 0, None),
        "a serving-only bind makes no placement decision"
    );
    degraded.stop();

    // Restoring the directories rebinds without rewriting a piece.
    move_members(root, lost, false);
    let mut restored = bind(root, Open::inherited()).unwrap();
    let mut c = restored.client();
    let state = c.tier_code().unwrap();
    assert_eq!((state.available_mask, state.created), (255, 0));
    assert_eq!(scan(root), files, "rebinding restored the same pieces");
    assert_eq!(answers(&mut c, &cut), expected);
    restored.stop();

    // A portable package materializes the same history and answers alike.
    let (db, code) = (root.join("db"), root.join("code"));
    let offline = 0b1100_0011;
    move_members(root, offline, true);
    let package = root.join("portable");
    let options = BackupOptions::default();
    let report = backup_code(&db, &package, options, &code).unwrap();
    assert_eq!(
        (report.store.store_id, report.store.head),
        (sealed.store, 256),
        "the package carried the sealed history"
    );
    let detached = root.join("detached");
    restore(&package, &detached, options).unwrap();
    move_members(root, offline, false);
    let mut plain = Running::legacy(&root.join("copy.sock"), &detached, Legacy::Bind);
    let mut reader = plain.client();
    let state = reader.tier_code().unwrap();
    assert!(!state.enabled, "a portable copy carries no coded binding");
    let restored_cut = reader.pin("main", None).unwrap();
    assert_eq!(answers(&mut reader, &restored_cut), expected);
    assert_eq!(
        reader
            .commit(&request("portable-1", mutation(3)))
            .unwrap()
            .sequence,
        257,
        "the portable copy is a full writable store"
    );
    plain.stop();
}
