use super::*;
use serde_json::json;

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap())
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

fn i32_at(bytes: &[u8], at: usize) -> i32 {
    i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn scalar() -> Series {
    let mut rows = Vec::with_capacity(GROUP * SLOTS);
    let mut documents = Vec::with_capacity(GROUP * COHORTS * COMMITS);
    for segment in 0..GROUP {
        for _ in 0..COHORTS {
            for slot in 0..COHORT {
                if slot < 18 {
                    rows.push((
                        json!({"writes": [0, 0, 0, 0]}),
                        json!({"verdict": "Committed"}),
                    ));
                    for _ in 0..4 {
                        documents.push(json!({"key": 1, "time": 10 + segment}));
                    }
                } else {
                    rows.push((json!({"writes": []}), json!({"verdict": "ReadOnly"})));
                }
            }
        }
    }
    Series {
        rows,
        documents,
        head: String::new(),
        feeds: vec![],
        points_sha256: String::new(),
        retries_sha256: String::new(),
        source_sha256: String::new(),
    }
}

fn parts() -> Vec<Expected> {
    (0..GROUP)
        .map(|i| Expected {
            root: vec![i as u8; 105],
            packs: vec![vec![0; i + 1]],
            routes: vec![0; i + 2],
            meta: 0,
            writes: 0,
        })
        .collect()
}

#[test]
fn offsets_carry_within_a_volume_and_reset_at_the_cut() {
    let series = scalar();
    let parts = parts();
    let Maps {
        directories,
        leaves,
        resident,
        minimum,
    } = build(&parts, &series, false).unwrap();
    assert_eq!(minimum, 10);
    assert_eq!(directories.len(), 2);
    assert_eq!(leaves.len(), 2);
    assert_eq!(resident, vec![false; GROUP]);

    for volume in 0..2 {
        assert_eq!(directories[volume].len(), PER_VOLUME * BASE);
        let mut pack = 0usize;
        let mut routes = 0usize;
        for local in 0..PER_VOLUME {
            let index = volume * PER_VOLUME + local;
            let block = &directories[volume][local * BASE..(local + 1) * BASE];
            assert_eq!(block[10], 1);
            assert_eq!(block[11], 0);
            assert_eq!(&block[12..117], &parts[index].root[..]);
            assert_eq!(u16_at(block, 0) as usize, BASE);
            assert_eq!(u32_at(block, 2) as usize, pack);
            assert_eq!(u32_at(block, 6) as usize, routes);
            pack += parts[index].packs[0].len();
            routes += parts[index].routes.len();
        }
        assert_eq!(leaves[volume].len(), 36);
        assert_eq!(leaves[volume][0], 2);
        assert_eq!(u32_at(&leaves[volume], 32), 0x0f << (volume * 4));
    }
}

#[test]
fn adaptive_uses_exact_sparse_bytes_and_marks_segments_resident() {
    let series = scalar();
    let parts = parts();
    let Maps {
        directories,
        leaves,
        resident,
        ..
    } = build(&parts, &series, true).unwrap();
    assert_eq!(resident, vec![true; GROUP]);
    assert_ne!(leaves[0], leaves[1]);
    for (volume, directory) in directories.iter().enumerate() {
        let entry = BASE + COMMITS + COHORTS;
        assert_eq!(entry, 265);
        assert_eq!(directory.len(), PER_VOLUME * entry);
        for local in 0..PER_VOLUME {
            let index = volume * PER_VOLUME + local;
            let block = &directory[local * entry..(local + 1) * entry];
            assert_eq!(u16_at(block, 0) as usize, entry);
            assert_eq!(block[10], 1);
            assert_eq!(block[11], 1);
            assert_eq!(block[BASE + COMMITS], (10 + index) as u8);
        }
    }
}

#[test]
fn mode_two_normalizes_times_and_dedups_masks_in_column_order() {
    let mut entries = vec![(7u8, 10i64); COHORTS * COMMITS];
    for c in 0..COHORTS {
        let base = c * COMMITS;
        if c % 2 == 1 {
            entries[base + 1].0 = 8;
            entries[base + 2].0 = 8;
        }
        if c == 0 {
            entries[base + 3].0 = 8;
        }
        let time = match c {
            0 => 14,
            3 => 11,
            _ => 10,
        };
        entries[base + 4].1 = time;
        entries[base + 5].1 = time;
    }
    let suffix = mode2(&entries).unwrap().expect("mode two fits");
    assert_eq!(suffix.len(), 519);
    assert_eq!(i32_at(&suffix, 0), 10);
    assert_eq!(suffix[4], 5);
    assert_eq!(suffix[5], 3);
    assert_eq!(suffix[6], 2);
    let column = |j: usize| &suffix[7 + j * 5..7 + (j + 1) * 5];
    assert_eq!(column(0), &[7u8, 7, 0, 0, 0][..]);
    assert_eq!(column(1), &[7u8, 8, 1, 0, 0][..]);
    assert_eq!(column(2), &[7u8, 8, 1, 0, 0][..]);
    assert_eq!(column(3), &[7u8, 8, 2, 0, 0][..]);
    assert_eq!(column(4), &[7u8, 7, 0, 4, 1][..]);
    assert_eq!(column(5), &[7u8, 7, 0, 4, 1][..]);
    assert_eq!(column(6), &[7u8, 7, 0, 0, 0][..]);
    let masks = 7 + COMMITS * 5;
    assert_eq!(u64_at(&suffix, masks), 0);
    assert_eq!(u64_at(&suffix, masks + 8), 0xAAAA_AAAA_AAAA_AAAA);
    assert_eq!(u64_at(&suffix, masks + 16), 1);
    let patterns = masks + 3 * 8;
    assert!(suffix[patterns..patterns + COHORTS].iter().all(|&b| b == 0));
    let second = &suffix[patterns + COHORTS..patterns + 2 * COHORTS];
    assert_eq!(&second[..4], &[0u8, 1, 1, 2][..]);
    assert!(second[4..].iter().all(|&b| b == 1));

    let mut three_keys = entries.clone();
    three_keys[0].0 = 1;
    three_keys[COMMITS].0 = 2;
    three_keys[2 * COMMITS].0 = 3;
    assert!(mode2(&three_keys).unwrap().is_none());

    let mut wide = entries.clone();
    wide[0].1 = 50;
    assert!(mode2(&wide).unwrap().is_none());
}

#[test]
fn preserving_per_column_histograms_can_force_paid_access() {
    let entries = (0..COHORTS * COMMITS)
        .map(|i| ((i % COMMITS) as u8, i64::from(i < COMMITS)))
        .collect::<Vec<_>>();
    let shifted = rotate(&entries);
    assert_eq!(charge(&entries).unwrap()["selected"], "sparse");
    let cost = charge(&shifted).unwrap();
    assert_eq!(cost["time_patterns"], 64);
    assert_eq!(cost["selected"], "paid");
    for j in 0..COMMITS {
        let mut times = shifted[j..].iter().step_by(COMMITS);
        assert_eq!(times.clone().filter(|e| e.1 == 1).count(), 1);
        assert!(times.all(|e| e.0 == j as u8));
    }
}
