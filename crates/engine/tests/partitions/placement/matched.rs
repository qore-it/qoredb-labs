//! Matched seeds across the digest control, the fixed cycle and least-loaded rows.
use super::*;
use crate::support::*;
use qoredb::{CodePlacement, TierReadMode};

fn copy_seed(source: &Path) -> tempfile::TempDir {
    let dir = temp();
    fs::create_dir(dir.path().join("db")).unwrap();
    fs::copy(source.join("db/store.qdb"), dir.path().join("db/store.qdb")).unwrap();
    super::support::slots(dir.path());
    dir
}

fn by_group(root: &Path, layout: &Physical) -> Vec<(String, [Vec<u8>; 4])> {
    layout
        .pieces
        .iter()
        .map(|piece| {
            let shards = piece.slots.map(|slot| {
                fs::read(member(root, slot).join(format!("{}.q42", piece.name))).unwrap()
            });
            (piece.name.clone(), shards)
        })
        .collect()
}

/// Every piece sits where the locator digest says, and no placement work is
/// charged for the control.
#[test]
fn digest_placement_is_the_default_and_keeps_the_digest_rotation() {
    let dir = sample(24);
    let root = dir.path();
    let mut server = serve(root, Setup::inherited(TierReadMode::Whole)).unwrap();
    let mut c = server.client();
    ready(&mut c, 24);
    assert!(c.tier_code().unwrap().enabled);
    let p = placement(&mut c);
    assert_eq!(p.mode, CodePlacement::Digest);
    assert_eq!((p.through, p.ranges), (24, 6));
    assert_eq!((p.durable, p.marker), (false, 0));

    let layout = physical(root);
    accounted(&p, &layout);
    // The digest rotation is unchanged: group g takes slot 2g + ((d1 >> g) & 1).
    for (name, rows) in scan(root) {
        let second = u8::from_str_radix(&name[2..4], 16).unwrap();
        assert_eq!(rows.len(), 4);
        for (slot, _) in rows {
            let group = slot / 2;
            assert_eq!(
                slot,
                2 * group + usize::from((second >> group) & 1),
                "digest {name} group {group}"
            );
        }
    }
    let cut = c.pin("main", None).unwrap();
    let before = answers(&mut c, &cut);
    server.stop();

    // The offline handle reports the same policy and inventory as the service.
    let store = open(root, None).unwrap();
    let offline = status(store.code_placement().unwrap());
    assert_eq!(
        (offline.mode, offline.durable, offline.marker),
        (p.mode, p.durable, p.marker)
    );
    assert_eq!((offline.through, offline.ranges), (p.through, p.ranges));
    assert_eq!(
        (offline.buckets, offline.slots, offline.peak),
        ([0; SLOTS], [0; SLOTS], 0)
    );
    assert_eq!(offline.store, p.store);
    assert_eq!(offline.head, p.head);
    drop(store);

    let mut resumed = serve(root, Setup::inherited(TierReadMode::Whole)).unwrap();
    let mut c = resumed.client();
    assert_eq!(answers(&mut c, &cut), before);
    resumed.stop();
}

/// The same sealed bytes land in different slots and answer identically.
#[test]
fn matched_seed_places_the_same_ranges_differently_and_answers_alike() {
    let seed = sample(32);
    let mut sealed = Vec::new();
    for mode in [
        CodePlacement::Digest,
        CodePlacement::Cycle,
        CodePlacement::Balanced,
    ] {
        let dir = copy_seed(seed.path());
        let root = dir.path();
        let mut server = serve(root, Setup::of(mode, TierReadMode::Whole)).unwrap();
        let mut c = server.client();
        ready(&mut c, 32);
        let p = placement(&mut c);
        assert_eq!(p.mode, mode);
        assert_eq!((p.through, p.ranges), (32, 8));
        assert_eq!(p.durable, mode != CodePlacement::Digest);
        if mode == CodePlacement::Digest {
            assert_eq!(p.marker, 0);
        } else {
            assert_eq!(p.marker, 108, "one durable marker per coded policy");
        }
        let layout = physical(root);
        accounted(&p, &layout);
        match mode {
            CodePlacement::Cycle => {
                // Eight ranges are exactly one balanced cycle.
                assert_eq!(layout.rows(), [1; SLOTS], "one row per range in a cycle");
                layout.pairwise();
            }
            CodePlacement::Balanced => layout.parity(),
            CodePlacement::Digest | CodePlacement::Online | CodePlacement::Window => {}
        }
        // Placement only chooses a slot inside each group: every group still
        // stores exactly one half piece per sealed range.
        let group_bytes = groups(&layout);
        assert_eq!(
            group_bytes, [group_bytes[0]; 4],
            "{mode:?} stores one half piece per range in every group"
        );
        let cut = c.pin("main", None).unwrap();
        sealed.push((mode, p, by_group(root, &layout), answers(&mut c, &cut)));
        server.stop();
    }

    let (_, initial, first, expected) = &sealed[0];
    for (mode, p, layout, found) in &sealed {
        assert_eq!(found, expected, "{mode:?} changed a pinned answer");
        assert_eq!((p.through, p.ranges), (32, 8));
        assert_eq!(p.store, initial.store);
        assert!(layout == first, "{mode:?} changed a shard name or body");
    }
}

fn groups(layout: &Physical) -> [u64; 4] {
    std::array::from_fn(|group| layout.bytes[2 * group] + layout.bytes[2 * group + 1])
}

/// A cycle numbers its buckets by range ordinal; growth continues the same
/// eight-row series.
#[test]
fn cycle_growth_continues_every_eight_ranges() {
    let dir = sample(32);
    let root = dir.path();
    let mut server = serve(root, Setup::of(CodePlacement::Cycle, TierReadMode::Whole)).unwrap();
    let mut c = server.client();
    ready(&mut c, 32);
    let layout = physical(root);
    assert_eq!(
        layout.rows(),
        [1; SLOTS],
        "one balanced cycle of eight ranges"
    );
    layout.pairwise();
    assert_eq!(layout.counts, [4; SLOTS]);
    accounted(&placement(&mut c), &layout);

    for index in 32..40 {
        commit(&mut c, index);
    }
    ready(&mut c, 40);
    let p = placement(&mut c);
    assert_eq!((p.through, p.ranges), (40, 10));
    assert_eq!(p.mode, CodePlacement::Cycle);
    let layout = physical(root);
    // Buckets 0 and 1 restart the series; the remaining six keep one range.
    assert_eq!(layout.rows(), [2, 2, 1, 1, 1, 1, 1, 1]);
    // Group bits come from the bucket ordinal, so growth shows up per slot.
    assert_eq!(
        layout.counts,
        [5, 5, 6, 4, 6, 4, 5, 5],
        "the partial cycle continues the documented bucket ordinal"
    );
    layout.parity();
    assert_eq!(
        4 * p.buckets.iter().sum::<u64>(),
        layout.total,
        "grown rows stay charged"
    );
    assert_eq!(p.marker, 108);
    accounted(&p, &layout);
    server.stop();
}

/// Least-loaded rows bound the worst link that a periodic history concentrates
/// on the fixed cycle.
#[test]
fn least_loaded_rows_bound_what_a_periodic_history_concentrates() {
    let seed = skew(256);
    let mut layouts = Vec::new();
    for mode in [CodePlacement::Cycle, CodePlacement::Balanced] {
        let dir = copy_seed(seed.path());
        let root = dir.path();
        let mut server = serve(root, Setup::of(mode, TierReadMode::Whole)).unwrap();
        let mut c = server.client();
        ready(&mut c, 256);
        let p = placement(&mut c);
        assert_eq!((p.through, p.ranges), (256, 64));
        let layout = physical(root);
        accounted(&p, &layout);
        let cut = c.pin("main", None).unwrap();
        layouts.push((p, by_group(root, &layout), layout, answers(&mut c, &cut)));
        server.stop();
    }

    let (cycle, cycle_files, cycle_layout, cycle_answers) = &layouts[0];
    let (balanced, balanced_files, balanced_layout, balanced_answers) = &layouts[1];
    assert_eq!(cycle.store, balanced.store);
    assert!(
        cycle_files == balanced_files,
        "periodic history produced different shards"
    );
    assert_eq!(
        cycle_answers, balanced_answers,
        "placement changed a pinned answer"
    );
    assert_eq!(
        cycle_layout.rows(),
        [8; SLOTS],
        "the heavy range repeats in one row of the fixed cycle"
    );
    assert_eq!(
        balanced_layout.pieces.len() as u64,
        balanced.ranges,
        "the same sealed ranges"
    );
    balanced_layout.parity();
    for layout in [cycle_layout, balanced_layout] {
        let groups = groups(layout);
        assert_eq!(
            groups, [groups[0]; 4],
            "each group still stores one half piece per sealed range"
        );
    }
    assert_eq!(cycle_layout.total, balanced_layout.total);

    let spread =
        |values: &[u64; SLOTS]| values.iter().max().unwrap() - values.iter().min().unwrap();
    assert!(
        spread(&cycle.buckets) > 4 * cycle_layout.max,
        "a periodic history aliases one row of the fixed cycle"
    );
    assert!(
        spread(&balanced.buckets) <= balanced_layout.max,
        "least-loaded rows keep the largest and smallest row within one piece"
    );
    assert!(
        balanced.peak < cycle.peak,
        "least-loaded rows lower the worst directed link: {} vs {}",
        balanced.peak,
        cycle.peak
    );
}
