use super::*;

fn example() -> Layout {
    let roles = vec![vec![0, 2, 4, 6], vec![0, 3, 5, 7], vec![1, 2, 4, 6]];
    Layout::new(&roles, &[5, 7, 10], &[2, 1]).expect("valid four-group layout")
}

#[test]
fn masks_cover_up_to_two_lanes_and_the_full_control() {
    assert_eq!(masks(1), vec![1]);
    assert_eq!(masks(4), vec![1, 2, 3, 4, 5, 6, 8, 9, 10, 12, 15]);
    let eight = masks(8);
    assert_eq!(eight.len(), 37);
    assert_eq!(&eight[..3], &[1, 2, 3]);
    assert_eq!(&eight[8..12], &[10, 12, 16, 17]);
    assert_eq!(*eight.last().expect("full mask"), 255);
    assert!(eight.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(
        eight
            .iter()
            .all(|mask| mask.count_ones() <= 2 || *mask == 255)
    );
}

#[test]
fn nonaligned_residues_use_the_absolute_offset() {
    assert_eq!(residue(5, 3, 4, 0), 0);
    assert_eq!(residue(5, 3, 4, 2), 1);
    assert_eq!(residue(5, 7, 4, 0), 1);
    assert_eq!(residue(5, 7, 4, 1), 2);
    assert_eq!(residue(5, 7, 4, 2), 2);
    assert_eq!(residue(5, 7, 4, 3), 2);
    assert_eq!(residue(1, 1, 8, 1), 1);
    assert_eq!(residue(1, 1, 8, 2), 0);
}

#[test]
fn nonaligned_parts_omit_empty_tails() {
    assert_eq!(
        (0..4).map(|lane| part(10, 4, lane)).collect::<Vec<_>>(),
        [3, 3, 2, 2]
    );
    assert_eq!(
        (0..8).map(|lane| part(3, 8, lane)).collect::<Vec<_>>(),
        [1, 1, 1, 0, 0, 0, 0, 0]
    );
    assert_eq!(part(0, 4, 0), 0);
}

#[test]
fn subspans_need_one_read_per_nonempty_lane_piece() {
    let (parts, reads) = split(7, 2, 8).expect("nonempty subspan");
    assert_eq!(reads, 2);
    assert_eq!(&parts[..8], &[1, 0, 0, 0, 0, 0, 0, 1]);
    let (parts, reads) = split(5, 10, 4).expect("aligned span");
    assert_eq!(reads, 4);
    assert_eq!(&parts[..4], &[2, 3, 3, 2]);
    let (parts, reads) = split(9_999, 1, 1).expect("single lane");
    assert_eq!(reads, 1);
    assert_eq!(parts[0], 1);
    assert!(split(0, 0, 4).expect("empty span").1 == 0);
}

#[test]
fn layout_accumulates_prior_slot_pieces() {
    let layout = example();
    assert_eq!(layout.row, [3, 4, 5]);
    assert_eq!(layout.slots[0][0], 7);
    assert_eq!(layout.prior[1][0], 3);
    assert_eq!(layout.prior[2][0], 0);
    assert_eq!(layout.first, [0, 2]);
}

#[test]
fn fanout_uses_prior_pieces_and_skips_a_held_group() {
    let roles = vec![vec![6, 0, 2, 4], vec![7, 1, 2, 5]];
    let layout = Layout::new(&roles, &[5, 7], &[2]).expect("valid layout");
    let tasks = [
        Task {
            base: 0,
            offset: 0,
            size: 3,
        },
        Task {
            base: 1,
            offset: 2,
            size: 2,
        },
    ];
    let value = fanout_at(&layout, &tasks, 4, Some(3)).expect("fan-out");
    assert_eq!(value["reads"], 6);
    assert_eq!(value["read_bytes"], 6);
    assert_eq!(value["lane_bytes"], json!([3, 3, 0, 0, 0, 0, 0, 0]));
}

#[test]
fn billing_counts_parts_residues_and_directed_links() {
    let layout = example();
    let value = billing(&layout, 4, 0, 3, 1, 2).expect("valid page");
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
            "checked_files": 2,
            "checked_parts": 8,
            "missing_parts": 2,
            "damaged_parts": 0,
            "created": 2,
            "repaired": 0,
            "target_read_bytes": 8,
            "donor_reads": 6,
            "donor_bytes": 8,
            "written_bytes": 4,
            "readback_bytes": 4,
            "links": [
                [0,0,0,0,0,0,0,0],
                [0,0,0,0,0,0,0,0],
                [1,2,0,0,0,0,0,0],
                [1,0,0,0,0,0,0,0],
                [1,2,0,0,0,0,0,0],
                [1,0,0,0,0,0,0,0],
                [0,0,0,0,0,0,0,0],
                [0,0,0,0,0,0,0,0]
            ],
            "max_unit_bytes": 7,
            "peak_turn_bytes": 1267
        })
    );
    let first = billing(&layout, 4, 0, 3, 1, 1).expect("first extent");
    assert_eq!(first["complete"], false);
    assert_eq!(first["through"], 12);
    assert_eq!(first["peak_turn_bytes"], 1267);
    let group: u64 = layout.row.iter().sum();
    assert_eq!(
        value["target_read_bytes"].as_u64().unwrap_or(0)
            + value["written_bytes"].as_u64().unwrap_or(0),
        group
    );
    assert_eq!(
        value["donor_bytes"],
        2 * value["written_bytes"].as_u64().unwrap_or(0)
    );
    assert_eq!(value["readback_bytes"], value["written_bytes"]);
}

#[test]
fn full_mask_recreates_every_target_part() {
    let layout = example();
    let value = billing(&layout, 8, 0, 3, 255, 2).expect("full control");
    assert_eq!(value["checked_parts"], 12);
    assert_eq!(value["missing_parts"], 12);
    assert_eq!(value["created"], 12);
    assert_eq!(value["target_read_bytes"], 0);
    assert_eq!(value["written_bytes"], 12);
    assert_eq!(value["readback_bytes"], 12);
    assert_eq!(value["donor_bytes"], 24);
    assert_eq!(value["donor_reads"], 24);
    assert_eq!(value["links"][2][0], 3);
    assert_eq!(value["links"][3][0], 4);
    assert_eq!(value["links"][4][1], 5);
    assert_eq!(value["links"][5][0], 4);
}

#[test]
fn residue_counts_match_a_brute_force_scan() {
    for lanes in [1, 4, 8] {
        for start in 0..23 {
            for len in 1..19 {
                let (parts, reads) = split(start, len, lanes).expect("span");
                assert_eq!(reads, len.min(lanes as u64));
                for (lane, got) in parts[..lanes].iter().enumerate() {
                    let want = (start..start + len)
                        .filter(|at| at % lanes as u64 == lane as u64)
                        .count() as u64;
                    assert_eq!(*got, want, "{start} {len} {lanes} {lane}");
                }
            }
        }
    }
}

#[test]
fn invalid_controls_and_overflow_are_rejected() {
    let layout = example();
    assert!(billing(&layout, 2, 0, 3, 1, 2).is_err());
    assert!(billing(&layout, 4, 0, 0, 1, 2).is_err());
    assert!(billing(&layout, 4, 0, 3, 7, 2).is_err());
    assert!(billing(&layout, 4, 0, 3, 1, 0).is_err());
    assert!(billing(&layout, 4, 0, 3, 1, 3).is_err());
    let roles = vec![vec![0, 2, 4, 6], vec![0, 3, 5, 7]];
    assert!(Layout::new(&roles, &[u64::MAX, u64::MAX], &[2]).is_err());
    assert!(Layout::new(&roles, &[5, 7], &[1, 1, 0]).is_err());
    assert!(Layout::new(&[vec![0, 2, 4, 6]], &[5], &[1, 1]).is_err());
}
