//! Bounded parallel scrub over whole extents, and the serial control.
use super::support::*;
use qoredb::service::ScrubPhase;
use std::collections::BTreeMap;

/// The real files of one group, keyed exactly as `read_extents` reports them.
fn group_extents(
    files: &BTreeMap<(usize, String), Vec<u8>>,
    group: u8,
) -> BTreeMap<(usize, String), Vec<u8>> {
    let slots = group_slots(group);
    files
        .iter()
        .filter(|((slot, _), _)| slots.contains(slot))
        .map(|(key, bytes)| (key.clone(), bytes.clone()))
        .collect()
}

fn written(files: &BTreeMap<(usize, String), Vec<u8>>) -> u64 {
    files.values().map(|bytes| bytes.len() as u64).sum()
}

#[test]
fn bounded_parallel_scrub_covers_every_extent_while_growth_continues() {
    let dir = ramp(24);
    let full = ramp(28);
    let root = dir.path();
    let sizes = sizes_after(root, 24, 28);
    let answers = reference(full.path());
    assert_eq!(seal_backlog(root, 24), 6);

    let mut server = bind(root, Plan::extents(3).scrub_parallel(5, 2, 2)).unwrap();
    let mut c = server.client();
    let config = workers(&mut c);
    assert_eq!(
        (config.scrub_batch, config.scrub_lanes),
        (2, 2),
        "the configured bound is reported before any work"
    );
    assert_eq!((config.transfers, config.turns, config.units), (0, 0, 0));
    ready(&mut c, 24);
    let state = wait_ranges(&mut c, 6);
    assert_eq!(state.extents, 2);

    let sweep = wait_sweep(&mut c, 24);
    assert_clean(&sweep, 6);
    let installed = read_extents(root);
    let group = wait_workers(&mut c, |state| state.turns > 0 && state.units > 0);
    assert_eq!(group.transfers, 2, "one transfer per physical extent");
    assert_eq!(group.max_transfer_ranges, 3);
    assert_eq!(
        group.max_transfer_bytes,
        *sizes.chunk_bytes(3).iter().max().unwrap()
    );
    assert_eq!((group.scrub_batch, group.scrub_lanes), (2, 2));
    assert!(
        (1..=2).contains(&group.max_live_lanes),
        "lanes exceeded the bound"
    );
    assert!(
        (1..=2).contains(&group.max_batch_units),
        "batch exceeded the bound"
    );
    assert!(group.max_batch_bytes > 0);
    assert!(group.scrub_us > 0 && group.max_scrub_us <= group.scrub_us);
    assert!(group.units >= state.extents, "an extent was never a unit");
    assert!(
        group.max_batch_bytes <= sizes.coded(),
        "a batch never exceeds the whole prefix"
    );

    // Growth and the sweep continue together; the healthy sweep rewrites nothing.
    for index in 24..28 {
        let receipt = c
            .commit(&request(&format!("w{index}"), ramp_put(index)))
            .unwrap();
        assert_eq!(receipt.sequence, index as u64 + 1);
    }
    ready(&mut c, 28);
    let grown = wait_ranges(&mut c, 7);
    let again = wait_sweep(&mut c, 28);
    assert_clean(&again, 7);
    assert_eq!((grown.external_ranges, grown.external_through), (7, 28));
    let later = c.code_workers().unwrap();
    assert!(
        later.turns > group.turns || later.units > group.units,
        "the worker stopped sweeping a grown prefix"
    );
    assert!(later.max_batch_units <= 2 && later.max_live_lanes <= 2);
    let now = read_extents(root);
    for (key, bytes) in &installed {
        assert_eq!(now.get(key), Some(bytes), "a healthy sweep changed a file");
    }
    let cut = c.pin("main", None).unwrap();
    assert_answers(&mut c, &cut, &answers);
    server.stop();
}

#[test]
fn scrub_geometry_is_validated_and_the_serial_option_still_checks_extents() {
    let dir = ramp(16);
    let root = dir.path();
    for (interval_ms, batch, lanes) in [
        (0, 1, 1),
        (60_001, 1, 1),
        (1, 0, 1),
        (1, 257, 1),
        (1, 1, 0),
        (1, 2, 3),
        (1, 4, 5),
        (1, 8, 9),
    ] {
        assert!(
            bind(
                root,
                Plan::extents(2).scrub_parallel(interval_ms, batch, lanes)
            )
            .is_err(),
            "parallel scrub accepted interval {interval_ms}, batch {batch}, lanes {lanes}"
        );
    }
    for (interval_ms, batch, lanes) in [(1, 1, 1), (20, 2, 2), (5, 8, 8), (5, 256, 8)] {
        let mut server = bind(
            root,
            Plan::extents(2).scrub_parallel(interval_ms, batch, lanes),
        )
        .unwrap();
        let mut c = server.client();
        let state = workers(&mut c);
        assert_eq!(
            (state.scrub_batch, state.scrub_lanes),
            (batch as u64, lanes as u64)
        );
        assert_eq!((state.turns, state.units), (0, 0));
        server.stop();
    }

    // The existing single-lane option keeps working over whole extents.
    assert_eq!(seal_backlog(root, 16), 4);
    let answers = reference(root);
    let mut server = bind(root, Plan::extents(2).serial_scrub(5)).unwrap();
    let mut c = server.client();
    ready(&mut c, 16);
    let state = wait_ranges(&mut c, 4);
    assert_eq!(state.extents, 2);
    let sweep = wait_sweep(&mut c, 16);
    assert_clean(&sweep, 4);
    let group = wait_workers(&mut c, |state| state.units > 0);
    assert_eq!(
        (group.scrub_batch, group.scrub_lanes),
        (1, 1),
        "the serial control runs one lane"
    );
    assert_eq!(group.max_live_lanes, 1);
    assert_eq!(group.max_batch_units, 1);
    assert!(group.units >= state.extents);
    assert!(group.scrub_us > 0 && group.max_scrub_us <= group.scrub_us);
    let cut = c.pin("main", None).unwrap();
    assert_answers(&mut c, &cut, &answers);
    server.stop();
}

/// A returned group is verified at whole-extent granularity and credited only
/// after the explicit handback, exactly like the single-file coded layout.
#[test]
fn a_missing_group_is_held_rebuilt_and_returned_over_full_extents() {
    let dir = sample(32);
    let root = dir.path();
    let answers = reference(root);
    assert_eq!(seal_backlog(root, 32), 8);
    let mut seeding = bind(root, Plan::extents(4)).unwrap();
    let mut c = seeding.client();
    ready(&mut c, 32);
    let state = wait_ranges(&mut c, 8);
    assert_eq!(state.extents, 2);
    let cut = c.pin("main", None).unwrap();
    let originals = read_extents(root);
    seeding.stop();

    // Two real groups: one held offline, one emptied in place.
    let mut populated: Vec<u8> = (0..4u8)
        .filter(|group| {
            let slots = group_slots(*group);
            originals.keys().any(|(slot, _)| slots.contains(slot))
        })
        .collect();
    assert!(
        populated.len() >= 2,
        "the prefix populates fewer than two coded groups"
    );
    let held = populated.remove(0);
    let empty = *populated.last().unwrap();
    assert_ne!(held, empty);
    let kept = group_extents(&originals, held);
    let cleared = group_extents(&originals, empty);
    assert!(!kept.is_empty() && !cleared.is_empty());
    let mask = 3u8 << (2 * held);
    move_members(root, mask, true);
    for path in group_files(root, empty) {
        fs::remove_file(path).unwrap();
    }

    let mut server = bind(root, Plan::extents(4).serve().serial_scrub(5)).unwrap();
    let mut c = server.client();
    let state = c.tier_code().unwrap();
    assert_eq!(state.available_mask, !mask);
    let waiting = wait_scrub(&mut c, "a parked sweep", |state| {
        matches!(state.phase, ScrubPhase::Waiting)
    });
    assert_eq!(waiting.held_group, Some(held));
    assert_eq!(
        (waiting.passes, waiting.verified_ranges),
        (0, 0),
        "a held group credited the prefix"
    );
    assert_eq!(
        (waiting.through, waiting.ranges),
        (32, 8),
        "the parked sweep did not cover the full extent prefix"
    );
    assert_eq!(waiting.target_through, 32);
    for slot in group_slots(held) {
        let work = &waiting.work.members[slot];
        assert_eq!(
            (work.checked, work.read_bytes, work.created),
            (0, 0, 0),
            "held slot {slot} was touched"
        );
    }
    // The emptied group is rebuilt one physical file per extent.
    let created: u64 = group_slots(empty)
        .iter()
        .map(|&slot| waiting.work.members[slot].created)
        .sum();
    assert_eq!(
        created,
        cleared.len() as u64,
        "the empty group was not rebuilt"
    );
    let replaced: u64 = group_slots(empty)
        .iter()
        .map(|&slot| waiting.work.members[slot].written_bytes)
        .sum();
    assert_eq!(replaced, written(&cleared));
    assert_files(root, &cleared);
    for group in (0..4u8).filter(|group| *group != held && *group != empty) {
        for slot in group_slots(group) {
            let work = &waiting.work.members[slot];
            let populated = originals.keys().any(|(index, _)| *index == slot);
            if populated {
                assert!(work.checked > 0, "donor slot {slot} was not checked");
            }
            assert_eq!(
                (work.missing, work.damaged, work.created, work.written_bytes),
                (0, 0, 0, 0),
                "donor slot {slot} was treated as loss"
            );
        }
    }

    // The foreground keeps serving while the group is held.
    assert_answers(&mut c, &cut, &answers);
    let early = c.code_scrub_return(empty).unwrap_or(false);
    assert!(!early, "an intact group was handed back");
    let early = c.code_scrub_return(held).unwrap_or(false);
    assert!(
        !early,
        "a handback before its directories returned was admitted"
    );

    move_members(root, mask, false);
    assert!(
        c.code_scrub_return(held).unwrap(),
        "the returned group was refused"
    );
    let complete = wait_scrub(&mut c, "a complete return", |state| {
        matches!(state.phase, ScrubPhase::Complete)
    });
    assert_eq!(complete.held_group, Some(held));
    assert_eq!(
        (complete.passes, complete.verified_ranges),
        (1, 8),
        "the returned group was not credited once"
    );
    let checked: u64 = group_slots(held)
        .iter()
        .map(|&slot| complete.return_work.members[slot].checked)
        .sum();
    assert_eq!(
        checked, 8,
        "the returned group was not checked range by range"
    );
    assert!(complete.return_work.pair_checks >= 8);
    let rewritten: u64 = group_slots(held)
        .iter()
        .map(|&slot| {
            complete.return_work.members[slot].written_bytes
                + complete.return_work.members[slot].created
        })
        .sum();
    assert_eq!(rewritten, 0, "an intact returned group was rewritten");
    assert_files(root, &kept);
    // The return was for maintenance only: serving routing stays degraded.
    assert_eq!(c.tier_code().unwrap().available_mask & mask, 0);
    assert_answers(&mut c, &cut, &answers);
    server.stop();

    // A normal rebind restores the full layout and carries no old credit.
    let mut rebound = bind(root, Plan::extents(4).serial_scrub(5)).unwrap();
    let mut c = rebound.client();
    assert_eq!(c.tier_code().unwrap().available_mask, u8::MAX);
    let fresh = wait_sweep(&mut c, 32);
    assert_clean(&fresh, 8);
    assert_files(root, &originals);
    assert_answers(&mut c, &cut, &answers);
    rebound.stop();
}
