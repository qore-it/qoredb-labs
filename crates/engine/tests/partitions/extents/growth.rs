//! Grouped installation, live growth and restart without rewriting extents.
use super::support::*;
use std::collections::BTreeSet;

const WIDTH: usize = 4;

#[test]
fn a_sealed_backlog_groups_by_width_and_growth_never_rewrites_an_extent() {
    let dir = ramp(20);
    let full = ramp(28);
    let root = dir.path();
    let sizes = sizes_after(root, 20, 28);
    let answers20 = reference(root);
    let answers28 = reference(full.path());

    let sealed = seal_backlog(root, 20);
    assert_eq!(sealed, 5, "the closed seed seals five ranges first");

    let mut server = bind(root, Plan::extents(WIDTH)).unwrap();
    let mut c = server.client();
    ready(&mut c, 20);
    let state = wait_ranges(&mut c, 5);
    assert_eq!((state.width, state.external_ranges), (WIDTH as u64, 5));
    assert_eq!(
        state.extents, 2,
        "four ranges group and the fifth installs without waiting"
    );
    assert_eq!(state.external_through, 20);
    assert_eq!(
        state.external_bytes,
        sizes.order[..5].iter().sum::<u64>(),
        "the first five sealed ranges are the same objects"
    );
    let installed = read_extents(root);
    let names: BTreeSet<_> = installed.keys().map(|(_, name)| name.clone()).collect();
    assert_eq!(names.len(), 2);
    let first = workers(&mut c);
    assert_eq!(first.transfers, 2, "one transfer per physical extent");
    assert_eq!(first.max_transfer_ranges, WIDTH as u64);
    assert_eq!(
        first.max_transfer_bytes,
        *sizes.chunk_bytes(WIDTH).first().unwrap(),
        "a transfer is charged its logical object bytes"
    );
    let mut cut = c.pin("main", None).unwrap();
    assert_answers(&mut c, &cut, &answers20);

    // One live range joins the prefix as its own immutable group.
    for index in 20..24 {
        let receipt = c
            .commit(&request(&format!("w{index}"), ramp_put(index)))
            .unwrap();
        assert_eq!(receipt.sequence, index as u64 + 1);
    }
    ready(&mut c, 24);
    let grown = wait_ranges(&mut c, 6);
    assert_eq!(grown.extents, 3);
    let after_one = read_extents(root);
    for (key, bytes) in &installed {
        assert_eq!(
            after_one.get(key),
            Some(bytes),
            "an installed extent changed"
        );
    }
    assert!(
        after_one.len() > installed.len(),
        "growth installed no new physical file"
    );
    let first_six: u64 = sizes.order[..6].iter().sum();
    assert_eq!(total(&after_one), 2 * first_six + 2 * odd_ranges(&sizes, 6));
    assert!(
        total(&after_one) < Expected::closed(&sizes, WIDTH).coded,
        "growth stored too many bytes"
    );
    server.stop();

    // A restart inherits the width and the installed files, then finishes.
    let mut resumed = bind(root, Plan::default()).unwrap();
    let mut c = resumed.client();
    let state = c.code_extents().unwrap();
    assert_eq!(
        (state.width, state.extents, state.durable),
        (WIDTH as u64, 3, true)
    );
    assert_eq!(
        c.tier_code().unwrap().created,
        0,
        "the restart rewrote a file"
    );
    for index in 24..28 {
        let receipt = c
            .commit(&request(&format!("w{index}"), ramp_put(index)))
            .unwrap();
        assert_eq!(receipt.sequence, index as u64 + 1);
    }
    ready(&mut c, 28);
    let finish = wait_ranges(&mut c, 7);
    assert_eq!(finish.external_ranges, 7);
    assert_eq!(finish.external_through, 28);
    assert_eq!(finish.external_bytes, sizes.bytes());
    assert_eq!(finish.coded_bytes, sizes.coded());
    assert_eq!(finish.reference_bytes, 76 * 7);
    let final_files = read_extents(root);
    for (key, bytes) in &after_one {
        assert_eq!(
            final_files.get(key),
            Some(bytes),
            "a restarted bind moved a file"
        );
    }
    let final_names: BTreeSet<_> = final_files.keys().map(|(_, name)| name.clone()).collect();
    assert_eq!(final_names.len() as u64, finish.extents);
    assert_eq!(finish.files, final_files.len() as u64);
    assert_eq!(total(&final_files), sizes.coded());
    let group = workers(&mut c);
    assert!(
        group.transfers >= 1,
        "the restarted bind transferred nothing"
    );
    assert!(group.max_transfer_ranges <= WIDTH as u64);
    assert!(group.max_transfer_bytes > 0 && group.max_transfer_bytes <= sizes.bytes());
    cut = c.pin("main", None).unwrap();
    assert_answers(&mut c, &cut, &answers28);
    resumed.stop();
}

/// Padding charged by the first `ranges` sealed ranges of the ramp seed.
fn odd_ranges(sizes: &Sizes, ranges: usize) -> u64 {
    sizes.order[..ranges]
        .iter()
        .filter(|len| *len % 2 == 1)
        .count() as u64
}
