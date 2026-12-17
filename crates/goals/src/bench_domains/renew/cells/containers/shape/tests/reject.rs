//! Refusals: malformed extents, identities and inventories never shape a container.
use super::*;

fn refused(plan: &Plan) -> bool {
    shape(plan, &generation(), 4, false).is_err()
}

fn row(plan: &Plan) -> PathBuf {
    plan.files.keys().next().cloned().expect("one row")
}

#[test]
fn lanes_must_be_one_four_or_eight() {
    let plan = plan(&[vec![9]]);
    for lanes in [0usize, 2, 3, 5, 6, 7, 9, 16] {
        assert!(shape(&plan, &generation(), lanes, false).is_err());
    }
    for lanes in [1usize, 4, 8] {
        assert!(shape(&plan, &generation(), lanes, false).is_ok());
    }
}

#[test]
fn the_generation_must_decode_to_thirty_two_bytes() {
    let plan = plan(&[vec![9]]);
    for generation in [
        String::new(),
        "0".repeat(63),
        "0".repeat(65),
        "g".repeat(64),
        generation() + "00",
    ] {
        assert!(shape(&plan, &generation, 4, false).is_err());
    }
}

#[test]
fn an_empty_inventory_is_refused() {
    assert!(refused(&plan(&[])));
}

#[test]
fn empty_ranges_and_empty_extent_counts_are_refused() {
    let mut length = plan(&[vec![9, 9], vec![9]]);
    length.objects[1].length = 0;
    assert!(refused(&length));
    let mut ranges = plan(&[vec![9, 9], vec![9]]);
    ranges.counts[0] = 0;
    assert!(refused(&ranges));
    let mut missing = plan(&[vec![9, 9], vec![9]]);
    missing.counts = vec![3];
    assert!(refused(&missing));
    let mut short = plan(&[vec![9, 9], vec![9]]);
    short.counts = vec![1];
    assert!(refused(&short));
}

#[test]
fn rotations_must_use_one_slot_per_group() {
    let mut doubled = plan(&[vec![9]]);
    doubled.roles[0] = vec![2, 3, 4, 6];
    assert!(refused(&doubled));
    let mut outside = plan(&[vec![9]]);
    outside.roles[0] = vec![0, 2, 4, 8];
    assert!(refused(&outside));
    let mut short = plan(&[vec![9]]);
    short.roles[0].pop();
    assert!(refused(&short));
}

#[test]
fn file_inventories_must_be_complete_and_unambiguous() {
    let mut missing = plan(&[vec![9, 9], vec![9]]);
    let path = row(&missing);
    missing.files.remove(&path);
    missing.file_units.remove(&path);
    assert!(refused(&missing));

    let mut extra = plan(&[vec![9]]);
    let slot = extra.roles[0][0];
    let duplicate = PathBuf::from(format!("slot-{slot}/{}.qex", hex(&sha(b"foreign"))));
    extra.files.insert(duplicate.clone(), vec![0; piece(9)]);
    extra.file_units.insert(duplicate, 0);
    assert!(refused(&extra));

    let mut short = plan(&[vec![9, 9], vec![9]]);
    let path = row(&short);
    short.files.get_mut(&path).expect("row").truncate(1);
    assert!(refused(&short));

    let mut unlisted = plan(&[vec![9, 9], vec![9]]);
    let path = row(&unlisted);
    unlisted.file_units.remove(&path);
    assert!(refused(&unlisted));
}

#[test]
fn rows_of_one_extent_must_share_their_identity() {
    for spec in [vec![vec![9]], vec![vec![9, 9]]] {
        let mut plan = plan(&spec);
        let path = row(&plan);
        let slot = path.parent().expect("slot directory").to_owned();
        let bytes = plan.files.remove(&path).expect("row");
        let extent = plan.file_units.remove(&path).expect("extent");
        let renamed = slot.join(format!("{}.qex", hex(&sha(b"renamed extent"))));
        plan.files.insert(renamed.clone(), bytes);
        plan.file_units.insert(renamed, extent);
        assert!(refused(&plan));
    }
}

#[test]
fn a_file_outside_the_named_extents_is_refused() {
    let mut plan = plan(&[vec![9]]);
    let slot = plan.roles[0][0];
    let path = PathBuf::from(format!("slot-{slot}/{}.qex", hex(&sha(b"outsider"))));
    plan.files.insert(path.clone(), vec![0; piece(9)]);
    plan.file_units.insert(path, 1);
    assert!(refused(&plan));
}

#[test]
fn an_extent_beyond_the_group_bound_is_refused() {
    assert!(refused(&plan(&[vec![17 * 1024 * 1024]])));
    assert!(refused(&plan(&[vec![6 * 1024 * 1024; 3]])));
}

#[test]
fn more_than_4096_extents_is_refused() {
    let spec: Vec<Vec<u64>> = (0..4097).map(|_| vec![1u64]).collect();
    assert!(refused(&plan(&spec)));
}
