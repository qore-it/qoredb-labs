//! Witness root and route census over every original extent.
use super::*;

fn run(spec: &[Vec<u64>]) -> (Plan, Shape) {
    let plan = plan(spec);
    let shape = shape(&plan, &generation(), 4, false).expect("packed shape");
    (plan, shape)
}

#[test]
fn the_root_matches_an_independent_witness_walk() {
    let specs: Vec<Vec<Vec<u64>>> = vec![
        vec![vec![9]],
        vec![vec![13, 7], vec![200], vec![5, 5, 5], vec![1]],
        (0..70).map(|_| vec![600, 600]).collect(),
    ];
    for spec in &specs {
        let (plan, shape) = run(spec);
        assert_eq!(
            shape.root,
            root(&plan, &shape.packs, &shape.lengths, &generation())
        );
        assert_eq!(shape.root.len(), 64);
        assert!(
            shape
                .root
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        );
    }
}

#[test]
fn the_root_is_bound_to_the_generation() {
    let spec = [vec![9, 9], vec![9]];
    let plan = plan(&spec);
    let first = shape(&plan, &generation(), 4, false).expect("packed shape");
    let second = shape(&plan, &hex(&sha(b"other generation")), 4, false).expect("packed shape");
    assert_ne!(first.root, second.root);
    assert_eq!(first.files, second.files);
    assert_eq!(first.lengths, second.lengths);
}

#[test]
fn the_root_is_bound_to_the_original_identity() {
    let mut plan = plan(&[vec![9, 9], vec![9]]);
    let before = shape(&plan, &generation(), 4, false).expect("packed shape");
    let renamed: Vec<PathBuf> = plan
        .file_units
        .iter()
        .filter(|(_, extent)| **extent == 0)
        .map(|(path, _)| path.clone())
        .collect();
    assert!(renamed.len() >= 4);
    let id = format!("{}.qex", hex(&sha(b"renamed extent")));
    for path in renamed {
        let slot = path.parent().expect("slot directory").to_owned();
        let bytes = plan.files.remove(&path).expect("row");
        let extent = plan.file_units.remove(&path).expect("extent");
        let renamed = slot.join(&id);
        plan.files.insert(renamed.clone(), bytes);
        plan.file_units.insert(renamed, extent);
    }
    let after = shape(&plan, &generation(), 4, false).expect("packed shape");
    assert_ne!(before.root, after.root);
    assert_eq!(before.files, after.files);
}

#[test]
fn the_root_is_bound_to_the_container_layout() {
    let packed = |count: usize| {
        let spec: Vec<Vec<u64>> = (0..count).map(|_| vec![8u64]).collect();
        let plan = plan(&spec);
        shape(&plan, &generation(), 4, false).expect("packed shape")
    };
    let whole = packed(32);
    let same = packed(32);
    assert_eq!(whole.root, same.root);
    let one_more = packed(33);
    assert!(one_more.packs.len() > whole.packs.len());
    assert_ne!(one_more.root, whole.root);
}

#[test]
fn route_bytes_count_every_extent_and_its_proof() {
    for (count, depth) in [
        (1usize, 0u64),
        (2, 1),
        (3, 2),
        (5, 3),
        (32, 5),
        (33, 6),
        (64, 6),
        (65, 7),
    ] {
        let spec: Vec<Vec<u64>> = (0..count).map(|_| vec![2u64]).collect();
        let (_, shape) = run(&spec);
        assert_eq!(shape.row_bytes, count as u64 * (120 + 32 * depth));
    }
}
