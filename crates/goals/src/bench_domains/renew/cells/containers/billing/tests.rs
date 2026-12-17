use super::*;

#[path = "tests/patch.rs"]
mod patch;

fn example() -> (Layout, Packed) {
    let roles = vec![vec![0, 2, 4, 6], vec![1, 3, 5, 7], vec![0, 2, 4, 6]];
    let layout = Layout::new(&roles, &[5, 7, 10], &[2, 1]).expect("valid four-group layout");
    let packed = Packed::new(
        &layout,
        &[0..1, 1..2],
        &[[3, 4, 3, 4, 3, 4, 3, 4], [5, 0, 5, 0, 5, 0, 5, 0]],
    )
    .expect("valid packs");
    (layout, packed)
}

fn ragged() -> (Layout, Packed) {
    let roles = vec![vec![0, 2, 4, 6], vec![1, 2, 5, 7], vec![0, 2, 4, 6]];
    let layout = Layout::new(&roles, &[11, 5, 9], &[2, 1]).expect("valid layout");
    let packed = Packed::new(
        &layout,
        std::slice::from_ref(&(0..2)),
        &[[11, 3, 14, 0, 11, 3, 11, 3]],
    )
    .expect("valid pack");
    (layout, packed)
}

/// Unequal rows per extent so a donor's chunk split can differ from the target.
fn flip() -> (Layout, Packed) {
    let roles = vec![vec![0, 2, 4, 6], vec![0, 3, 5, 7], vec![0, 2, 4, 6]];
    let layout = Layout::new(&roles, &[11, 9, 3], &[2, 1]).expect("valid layout");
    let packed = Packed::new(
        &layout,
        std::slice::from_ref(&(0..2)),
        &[[13, 0, 8, 5, 8, 5, 8, 5]],
    )
    .expect("valid pack");
    (layout, packed)
}

#[test]
fn packs_concatenate_each_slot_across_their_extents() {
    let (layout, packed) = ragged();
    assert_eq!(packed.start[0], [0; SLOTS]);
    assert_eq!(packed.start[1], [6, 3, 9, 0, 6, 3, 6, 3]);
    assert_eq!(packed.lengths[0], [11, 3, 14, 0, 11, 3, 11, 3]);
    assert_eq!(
        packed.lengths[0][2],
        layout.piece[0][2] + layout.piece[1][2]
    );
    let (_, sample) = example();
    assert_eq!(sample.start[1], [0; SLOTS], "a new pack restarts at zero");
}

#[test]
fn packed_inventory_must_cover_consecutive_extents_and_lengths() {
    let (layout, _) = example();
    let sizes = [[3, 4, 3, 4, 3, 4, 3, 4], [5, 0, 5, 0, 5, 0, 5, 0]];
    assert!(Packed::new(&layout, &[0..1, 1..2], &sizes[..1]).is_err());
    assert!(Packed::new(&layout, &[1..2, 0..1], &sizes).is_err());
    assert!(
        Packed::new(&layout, std::slice::from_ref(&(0..1)), &sizes[..1]).is_err(),
        "an unclaimed extent is rejected"
    );
    assert!(Packed::new(&layout, &[0..1, 2..3], &sizes).is_err());
    assert!(Packed::new(&layout, &[0..1, 1..2], &[[3, 4, 3, 4, 3, 4, 3, 4]; 2]).is_err());
}

#[test]
fn packed_sweep_matches_a_hand_checked_bill() {
    let (layout, packed) = example();
    let value = billing(&layout, &packed, 4, false, 0, 3, 1).expect("valid sweep");
    assert_eq!(
        value,
        json!({
            "target": 0,
            "held": 3,
            "lanes": 4,
            "through": 18,
            "ranges": 3,
            "extents": 2,
            "complete": true,
            "record_bytes": 1224,
            "checked_files": 3,
            "checked_parts": 11,
            "missing_parts": 3,
            "damaged_parts": 0,
            "created": 3,
            "repaired": 0,
            "target_read_bytes": 8,
            "donor_reads": 6,
            "donor_bytes": 8,
            "written_bytes": 4,
            "readback_bytes": 4,
            "links": [
                [0,0,0,0,0,0,0,0],
                [0,0,0,0,0,0,0,0],
                [3,0,0,0,0,0,0,0],
                [0,1,0,0,0,0,0,0],
                [3,0,0,0,0,0,0,0],
                [0,1,0,0,0,0,0,0],
                [0,0,0,0,0,0,0,0],
                [0,0,0,0,0,0,0,0]
            ],
            "max_unit_bytes": 7,
            "peak_turn_bytes": 1451
        })
    );
    let clean = billing(&layout, &packed, 4, false, 0, 3, 0).expect("clean sweep");
    assert_eq!(clean["target_read_bytes"], 12);
    assert_eq!(clean["written_bytes"], 0);
    assert_eq!(clean["donor_reads"], 0);
    assert_eq!(clean["created"], 0);
    assert_eq!(clean["peak_turn_bytes"], 1445);
}

#[test]
fn packing_modes_keep_file_counts_and_replacement_volumes() {
    let (layout, packed) = ragged();
    for lanes in [1, 4, 8] {
        for mask in masks(lanes) {
            let stripe = billing(&layout, &packed, lanes, false, 0, 3, mask).expect("stripe");
            let contiguous = billing(&layout, &packed, lanes, true, 0, 3, mask).expect("chunks");
            for key in [
                "checked_files",
                "checked_parts",
                "missing_parts",
                "created",
                "target_read_bytes",
                "donor_bytes",
                "written_bytes",
                "readback_bytes",
                "max_unit_bytes",
                "peak_turn_bytes",
                "links",
            ] {
                assert_eq!(stripe[key], contiguous[key], "{lanes} {mask} {key}");
            }
            assert!(
                contiguous["donor_reads"].as_u64() >= stripe["donor_reads"].as_u64(),
                "{lanes} {mask}"
            );
        }
    }
}

#[test]
fn contiguous_donor_reads_split_at_the_donor_packing_offset() {
    let (layout, packed) = ragged();
    let stripe = billing(&layout, &packed, 4, false, 0, 3, 4).expect("stripe");
    let contiguous = billing(&layout, &packed, 4, true, 0, 3, 4).expect("chunks");
    assert_eq!(stripe["written_bytes"], 4);
    assert_eq!(stripe["donor_bytes"], 8);
    assert_eq!(stripe["donor_reads"], 6);
    assert_eq!(contiguous["donor_reads"], 7);
    assert_eq!(contiguous["donor_bytes"], 8);
    for mode in [&stripe, &contiguous] {
        assert_eq!(mode["links"][2][0], 3);
        assert_eq!(mode["links"][4][0], 3);
        assert_eq!(mode["links"][2][1], 1);
        assert_eq!(mode["links"][5][1], 1);
    }
    assert_eq!(stripe["checked_parts"], 7);
    assert_eq!(stripe["missing_parts"], 2);
    assert_eq!(stripe["target_read_bytes"], 10);
}

#[test]
fn target_reads_and_replacements_cover_the_target_group() {
    let (layout, packed) = ragged();
    let rows: u64 = layout.row.iter().sum();
    for contiguous in [false, true] {
        for mask in [0, 1, 8] {
            let value = billing(&layout, &packed, 4, contiguous, 0, 3, mask).expect("sweep");
            let read = value["target_read_bytes"].as_u64().expect("read");
            let written = value["written_bytes"].as_u64().expect("written");
            assert_eq!(read + written, rows, "{contiguous} {mask}");
            assert_eq!(value["donor_bytes"], json!(2 * written));
            assert_eq!(value["readback_bytes"], value["written_bytes"]);
        }
    }
}

#[test]
fn contiguous_points_read_each_lane_chunk_they_touch() {
    let (layout, packed) = ragged();
    let tasks = [points::Task {
        base: 2,
        offset: 4,
        size: 2,
    }];
    let stripe = fanout_at(&layout, &packed, &tasks, 4, false, None).expect("stripe");
    assert_eq!(stripe["reads"], 2);
    assert_eq!(stripe["read_bytes"], 2);
    assert_eq!(stripe["lane_bytes"], json!([1, 0, 0, 1, 0, 0, 0, 0]));
    let contiguous = fanout_at(&layout, &packed, &tasks, 4, true, None).expect("chunks");
    assert_eq!(contiguous["reads"], 2);
    assert_eq!(contiguous["read_bytes"], 2);
    assert_eq!(contiguous["lane_bytes"], json!([0, 1, 1, 0, 0, 0, 0, 0]));
}

#[test]
fn a_held_group_is_skipped_before_two_point_roles_are_chosen() {
    let (layout, packed) = ragged();
    let tasks = [points::Task {
        base: 2,
        offset: 4,
        size: 2,
    }];
    let value = fanout_at(&layout, &packed, &tasks, 4, false, Some(1)).expect("held");
    assert_eq!(value["reads"], 2);
    assert_eq!(value["lane_bytes"], json!([2, 0, 0, 0, 0, 0, 0, 0]));
    let value = fanout_at(&layout, &packed, &tasks, 4, false, Some(3)).expect("held three");
    assert_eq!(value["lane_bytes"], json!([1, 0, 0, 1, 0, 0, 0, 0]));
}

#[test]
fn cold_open_charges_earlier_lanes_then_abandons_the_target_role() {
    let (layout, packed) = ragged();
    let clean = cold_at(&layout, &packed, 4, false, None, None).expect("clean open");
    assert_eq!(clean["lane_bytes"], json!([6, 7, 5, 4, 0, 0, 0, 0]));
    assert_eq!(clean["read_bytes"], 22);
    assert_eq!(clean["reads"], 16);
    let lost = cold_at(&layout, &packed, 4, false, None, Some((0, 4))).expect("lost lane");
    assert_eq!(lost["lane_bytes"], json!([9, 10, 5, 4, 0, 0, 0, 0]));
    assert_eq!(lost["read_bytes"], 28);
    assert_eq!(lost["reads"], 20);
}

#[test]
fn cold_open_aborts_a_lost_lane_in_ascending_order() {
    let (layout, packed) = ragged();
    let value = cold_at(&layout, &packed, 4, false, None, Some((0, 8))).expect("last lane");
    assert_eq!(value["lane_bytes"], json!([9, 10, 8, 4, 0, 0, 0, 0]));
    assert_eq!(value["read_bytes"], 31);
    assert_eq!(value["reads"], 22);
}

#[test]
fn contiguous_chunks_cover_each_packed_slot_file_exactly() {
    let (layout, packed) = ragged();
    for lanes in [1, 4, 8] {
        let mut per_slot = [[0u64; SLOTS]; SLOTS];
        for range in 0..layout.roles.len() {
            let extent = layout.unit[range];
            for &slot in &layout.roles[range] {
                let offset = packed.start[extent][slot] + layout.prior[range][slot];
                let (counts, _) = segments(offset, layout.row[range], lanes);
                for lane in 0..lanes {
                    per_slot[slot][lane] += counts[lane];
                }
            }
        }
        for slot in 0..SLOTS {
            let length = packed.lengths[0][slot];
            for (lane, got) in per_slot[slot].iter().enumerate().take(lanes) {
                assert_eq!(*got, part(length, lanes, lane), "{lanes} {slot} {lane}");
            }
            assert_eq!(per_slot[slot].iter().sum::<u64>(), length, "{lanes} {slot}");
        }
    }
}

fn sample(layout: &Layout, packed: &Packed, lanes: usize) -> shape::Shape {
    let mut slot_bytes = [[0u64; SLOTS]; SLOTS];
    for (slot, row) in slot_bytes.iter_mut().enumerate() {
        for (lane, cell) in row.iter_mut().enumerate().take(lanes) {
            *cell = packed
                .lengths
                .iter()
                .map(|l| part(l[slot], lanes, lane))
                .sum();
        }
    }
    let mut files = BTreeMap::new();
    for (index, span) in packed.packs.iter().enumerate() {
        let after = THROUGH * layout.first[span.start] as u64;
        for (slot, &total) in packed.lengths[index].iter().enumerate() {
            for lane in 0..lanes {
                let bytes = part(total, lanes, lane);
                if bytes == 0 {
                    continue;
                }
                files.insert(
                    PathBuf::from(format!("slot-{slot}/lane-{lane}/{after:016x}.qpc")),
                    vec![0u8; bytes as usize],
                );
            }
        }
    }
    let extents = layout.counts.len() as u64;
    let address = 120 + 32 * extents.next_power_of_two().ilog2() as u64;
    shape::Shape {
        files,
        packs: packed.packs.clone(),
        lengths: packed
            .lengths
            .iter()
            .map(|l| std::array::from_fn(|slot| l[slot] as usize))
            .collect(),
        root: String::new(),
        row_bytes: extents * address,
        slot_bytes,
    }
}

#[test]
fn the_container_totals_must_match_the_original_extents() {
    let (layout, packed) = ragged();
    for lanes in [1, 4, 8] {
        let good = sample(&layout, &packed, lanes);
        verify(&layout, &packed, &good, lanes).expect("consistent container");
        let mut routes = sample(&layout, &packed, lanes);
        routes.row_bytes += 32;
        assert!(verify(&layout, &packed, &routes, lanes).is_err());
        let mut lanes_bad = sample(&layout, &packed, lanes);
        lanes_bad.slot_bytes[2][lanes - 1] += 1;
        assert!(verify(&layout, &packed, &lanes_bad, lanes).is_err());
    }
}

#[test]
fn lane_segments_are_residues_with_consecutive_starts() {
    for lanes in [1, 4, 8] {
        for offset in 0..10u64 {
            for length in 1..9u64 {
                let (counts, starts) = segments(offset, length, lanes);
                assert_eq!(starts[0], 0);
                assert_eq!(counts[..lanes].iter().sum::<u64>(), length);
                for lane in 0..lanes {
                    let brute = (offset..offset + length)
                        .filter(|at| at % lanes as u64 == lane as u64)
                        .count() as u64;
                    assert_eq!(counts[lane], brute, "{offset} {length} {lanes} {lane}");
                    if lane > 0 {
                        assert_eq!(starts[lane], starts[lane - 1] + counts[lane - 1]);
                    }
                    assert_eq!(counts[lane], residue(offset, length, lanes, lane));
                }
            }
        }
    }
    for length in 0..9u64 {
        let mut total = 0u64;
        for lane in 0..4 {
            total += part(length, 4, lane);
        }
        assert_eq!(total, length);
    }
}

#[test]
fn invalid_controls_are_rejected() {
    let (layout, packed) = example();
    assert!(billing(&layout, &packed, 2, false, 0, 3, 1).is_err());
    assert!(billing(&layout, &packed, 4, false, 0, 0, 1).is_err());
    assert!(billing(&layout, &packed, 4, false, 0, 3, 7).is_err());
    assert!(billing(&layout, &packed, 8, false, 0, 3, 255).is_ok());
    assert!(cold_at(&layout, &packed, 4, false, Some(4), None).is_err());
    assert!(cold_at(&layout, &packed, 4, false, None, Some((4, 1))).is_err());
    assert!(cold_at(&layout, &packed, 4, false, None, Some((0, 7))).is_err());
    assert!(fanout_at(&layout, &packed, &[], 3, false, None).is_err());
    let roles = vec![vec![0, 2, 4, 6], vec![0, 3, 5, 7]];
    assert!(Layout::new(&roles, &[u64::MAX, u64::MAX], &[2]).is_err());
    assert!(Layout::new(&roles, &[5, 7], &[1, 1, 0]).is_err());
    assert!(Layout::new(&[vec![0, 2, 4, 6]], &[5], &[1, 1]).is_err());
}
