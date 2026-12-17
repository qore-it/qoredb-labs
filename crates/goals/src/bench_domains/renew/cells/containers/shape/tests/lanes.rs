//! Stripe control: every lane gets its own bytes, and empty lanes get no file.
use super::*;

fn run(spec: &[Vec<u64>], lanes: usize, contiguous: bool) -> (Plan, Shape) {
    let plan = plan(spec);
    let shape = shape(&plan, &generation(), lanes, contiguous).expect("packed shape");
    (plan, shape)
}

fn path(slot: usize, lane: usize, after: u64) -> PathBuf {
    PathBuf::from(format!("slot-{slot}/lane-{lane}/{after:016x}.qpc"))
}

#[test]
fn striped_lanes_take_every_nth_byte_of_the_packed_slot() {
    let spec = [vec![13, 17], vec![64], vec![7, 1]];
    for lanes in [1usize, 4, 8] {
        let (plan, shape) = run(&spec, lanes, false);
        let addresses = addresses(&plan, &shape.packs);
        for (index, range) in shape.packs.iter().enumerate() {
            for slot in 0..SLOTS {
                let file = slot_row(&plan, range, slot);
                let mut written = 0usize;
                for lane in 0..lanes {
                    let expected = striped(&file, lanes, lane);
                    written += expected.len();
                    match shape.files.get(&path(slot, lane, addresses[index])) {
                        Some(found) => assert_eq!(*found, expected),
                        None => assert!(expected.is_empty()),
                    }
                }
                assert_eq!(written, file.len());
                assert_eq!(file.len(), shape.lengths[index][slot]);
            }
        }
    }
}

#[test]
fn contiguous_lanes_take_consecutive_chunks_of_each_range() {
    let spec = [vec![30, 17], vec![5], vec![64, 2, 9]];
    let (plan, shape) = run(&spec, 8, true);
    let addresses = addresses(&plan, &shape.packs);
    let rows = extent_ranges(&plan);
    for (index, range) in shape.packs.iter().enumerate() {
        for slot in 0..SLOTS {
            let file = slot_row(&plan, range, slot);
            if file.is_empty() {
                continue;
            }
            let mut parts = vec![Vec::new(); 8];
            let mut at = 0usize;
            for extent in range.clone() {
                for &row in &rows[extent] {
                    if !plan.roles[row].contains(&slot) {
                        continue;
                    }
                    let piece = piece(plan.objects[row].length);
                    let mut cursor = at;
                    for (lane, part) in parts.iter_mut().enumerate() {
                        let bytes = chunk(at, piece, 8, lane);
                        part.extend_from_slice(&file[cursor..cursor + bytes]);
                        cursor += bytes;
                    }
                    assert_eq!(cursor, at + piece);
                    at += piece;
                }
            }
            assert_eq!(at, file.len());
            for (lane, bytes) in parts.iter().enumerate() {
                match shape.files.get(&path(slot, lane, addresses[index])) {
                    Some(found) => assert_eq!(found, bytes),
                    None => assert!(bytes.is_empty()),
                }
            }
        }
    }
}

#[test]
fn both_splits_preserve_slot_contents_and_per_lane_lengths() {
    let spec = [vec![30, 17], vec![5], vec![64, 2, 9]];
    let (plan, striped_side) = run(&spec, 8, false);
    let (_, contiguous_side) = run(&spec, 8, true);
    assert_eq!(contiguous_side.slot_bytes, striped_side.slot_bytes);
    let addresses = addresses(&plan, &striped_side.packs);
    for (index, range) in striped_side.packs.iter().enumerate() {
        for slot in 0..SLOTS {
            let mut expected = slot_row(&plan, range, slot);
            let mut found = Vec::new();
            for lane in 0..8 {
                if let Some(bytes) = contiguous_side
                    .files
                    .get(&path(slot, lane, addresses[index]))
                {
                    found.extend_from_slice(bytes);
                }
            }
            expected.sort_unstable();
            found.sort_unstable();
            assert_eq!(found, expected);
        }
    }
}

#[test]
fn only_occupied_slots_and_nonempty_lanes_get_files() {
    let plan = plan(&[vec![3]]);
    let shape = shape(&plan, &generation(), 8, false).expect("packed shape");
    let occupied: BTreeSet<usize> = plan.roles[0].iter().copied().collect();
    assert_eq!(occupied.len(), 4);
    assert_eq!(piece(3), 2);
    assert_eq!(shape.files.len(), 4 * 2);
    for slot in 0..SLOTS {
        for lane in 0..8 {
            assert_eq!(
                shape.files.contains_key(&path(slot, lane, 0)),
                occupied.contains(&slot) && lane < 2
            );
        }
    }
}

#[test]
fn a_mixed_history_occupies_every_slot_and_lane() {
    let lanes = 4usize;
    let plan = plan(&[
        vec![9, 13],
        vec![5],
        vec![64, 31, 2],
        vec![1],
        vec![7],
        vec![3],
    ]);
    let shape = shape(&plan, &generation(), lanes, false).expect("packed shape");
    let used: BTreeSet<usize> = plan.roles.iter().flatten().copied().collect();
    assert_eq!(used, (0..SLOTS).collect::<BTreeSet<_>>());
    let mut expected = 0usize;
    for (index, _) in shape.packs.iter().enumerate() {
        for length in shape.lengths[index] {
            expected += length.min(lanes);
        }
    }
    assert_eq!(shape.files.len(), expected);
    for slot in 0..SLOTS {
        let written: u64 = shape.slot_bytes[slot].iter().sum();
        let declared: u64 = shape
            .packs
            .iter()
            .enumerate()
            .map(|(index, _)| shape.lengths[index][slot] as u64)
            .sum();
        assert_eq!(written, declared);
        assert_eq!(shape.slot_bytes[slot][0] > 0, used.contains(&slot));
    }
}
