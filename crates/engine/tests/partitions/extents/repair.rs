//! Whole-extent repair pages and physical file rebuilds.
use super::support::*;
use qoredb::CodeRepairOptions;

const WIDTH: usize = 4;
const RANGES: u64 = 8;

#[test]
fn repair_pages_are_whole_extents_and_rebuild_missing_physical_files() {
    let dir = sample(32);
    let root = dir.path();
    let (db, code) = (root.join("db"), root.join("code"));
    let answers = reference(root);
    assert_eq!(seal_backlog(root, 32), 8);
    let mut server = bind(root, Plan::extents(WIDTH)).unwrap();
    let mut c = server.client();
    ready(&mut c, 32);
    let state = wait_ranges(&mut c, RANGES);
    assert_eq!(state.extents, 2);
    let original = read_extents(root);
    let head = c.pin("main", None).unwrap();
    server.stop();

    let page = |after: u64, ranges: usize, group: Option<u8>| {
        Store::repair_code(
            &db,
            StoreOptions::default(),
            &code,
            CodeRepairOptions {
                after,
                ranges,
                group,
                withhold: None,
                source_dir: None,
            },
        )
    };

    // A limit below one extent cannot cover any whole group.
    for ranges in [1usize, 2, 3] {
        assert!(
            page(0, ranges, None).is_err(),
            "a {ranges}-range page cannot cover a {WIDTH}-range extent"
        );
    }
    // A start position inside an extent is not a group boundary.
    assert!(
        page(4, WIDTH, None).is_err(),
        "a repair started inside a coded extent"
    );
    // A limit that stops inside the tail still ends on a whole group.
    for ranges in [5usize, 6, 7] {
        let tail = page(0, ranges, None).unwrap();
        assert_eq!(
            (tail.scanned_ranges, tail.through, tail.next),
            (WIDTH as u64, 16, Some(16)),
            "a {ranges}-range page split a coded extent"
        );
    }

    // Two whole-extent pages land on group boundaries and change nothing healthy.
    let first = page(0, WIDTH, None).unwrap();
    assert_eq!(
        (first.scanned_ranges, first.after, first.through, first.next),
        (WIDTH as u64, 0, 16, Some(16)),
        "a whole-extent page ends on an extent boundary"
    );
    assert_eq!(
        first.members.iter().map(|m| m.written_bytes).sum::<u64>(),
        0,
        "a healthy repair rewrote a shard"
    );
    let second = page(16, WIDTH, None).unwrap();
    assert_eq!(
        (second.scanned_ranges, second.through, second.next),
        (WIDTH as u64, 32, None)
    );
    assert_eq!(read_extents(root), original);

    // One page may cover several extents without splitting any.
    let whole = page(0, RANGES as usize, None).unwrap();
    assert_eq!(
        (whole.scanned_ranges, whole.through, whole.next),
        (RANGES, 32, None)
    );

    // Lose one whole group: every extent file for its slots is gone.
    let group = 2u8;
    let slots = group_slots(group);
    let expected = original
        .keys()
        .filter(|(slot, _)| slots.contains(slot))
        .count() as u64;
    assert!(expected >= 2, "the group held no extent files");
    for path in group_files(root, group) {
        fs::remove_file(path).unwrap();
    }
    let report = page(0, RANGES as usize, Some(group)).unwrap();
    assert_eq!((report.group, report.withhold), (Some(group), None));
    assert_eq!(report.scanned_ranges, RANGES);
    let created: u64 = slots.iter().map(|&slot| report.members[slot].created).sum();
    let written: u64 = slots
        .iter()
        .map(|&slot| report.members[slot].written_bytes)
        .sum();
    assert_eq!(created, expected, "one physical file per rebuilt extent");
    assert_eq!(
        written,
        original
            .iter()
            .filter(|((slot, _), _)| slots.contains(slot))
            .map(|(_, bytes)| bytes.len() as u64)
            .sum::<u64>(),
        "a rebuilt file is charged its physical bytes"
    );
    for slot in slots {
        assert!(report.members[slot].repaired == 0);
        assert_eq!(
            report.members[slot].written_bytes,
            report.members[slot].readback_bytes
        );
    }
    assert_eq!(
        read_extents(root),
        original,
        "the rebuilt extents are not the original concatenations"
    );

    // The repaired store opens, credits the full layout and serves exactly.
    let reopened = Store::open_code(&db, StoreOptions::default(), &code).unwrap();
    let code_state = reopened.tier_code().unwrap();
    assert_eq!(code_state.available_mask, u8::MAX);
    let state = reopened.code_extents().unwrap();
    assert_eq!((state.extents, state.files), (2, original.len() as u64));
    drop(reopened);
    let mut served = bind(root, Plan::extents(WIDTH)).unwrap();
    let mut c = served.client();
    assert_answers(&mut c, &head, &answers);
    served.stop();
}
