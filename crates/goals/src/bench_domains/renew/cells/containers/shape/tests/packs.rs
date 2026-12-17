//! Container boundaries: complete extents only, under all three caps.
use super::*;

fn run(spec: &[Vec<u64>]) -> (Plan, Shape) {
    let plan = plan(spec);
    let shape = shape(&plan, &generation(), 4, false).expect("packed shape");
    (plan, shape)
}

fn basenames(shape: &Shape) -> BTreeSet<String> {
    shape
        .files
        .keys()
        .map(|path| {
            path.file_name()
                .expect("packed name")
                .to_str()
                .expect("utf-8")
                .to_owned()
        })
        .collect()
}

/// Every container holds complete extents and the counts sum to the ranges.
fn check(plan: &Plan, shape: &Shape) {
    let mut first = 0;
    let mut names = BTreeSet::new();
    for (index, range) in shape.packs.iter().enumerate() {
        assert_eq!(range.start, first, "containers skip or overlap an extent");
        first = range.end;
        assert_eq!(shape.lengths[index], lengths(plan, range));
        let rows: usize = range.clone().map(|e| plan.counts[e]).sum();
        if range.len() > 1 {
            assert!(rows <= 128);
        }
        assert!(range.len() <= 32);
        assert!(
            shape.lengths[index]
                .iter()
                .all(|size| *size <= 8 * 1024 * 1024)
        );
        names.insert(format!("{:016x}", addresses(plan, &shape.packs)[index]));
    }
    assert_eq!(first, plan.counts.len(), "containers omit an extent");
    assert_eq!(
        basenames(shape),
        names
            .into_iter()
            .map(|name| format!("{name}.qpc"))
            .collect::<BTreeSet<_>>()
    );
}

#[test]
fn containers_hold_at_most_thirty_two_extents_and_128_ranges() {
    let spec: Vec<_> = (0..70).map(|i| vec![600 + i as u64 * 7, 700]).collect();
    let (plan, shape) = run(&spec);
    assert_eq!(shape.packs, vec![0..32, 32..64, 64..70]);
    check(&plan, &shape);
    let expected: usize = shape
        .packs
        .iter()
        .enumerate()
        .map(|(index, _)| shape.lengths[index].iter().filter(|s| **s > 0).count() * 4)
        .sum();
    assert_eq!(shape.files.len(), expected);
}

#[test]
fn a_wider_extent_stands_alone() {
    let (plan, shape) = run(&[vec![4096; 200], vec![4096; 100], vec![4096; 100]]);
    assert_eq!(shape.packs, vec![0..1, 1..2, 2..3]);
    check(&plan, &shape);
}

#[test]
fn a_full_container_closes_before_the_next_extent() {
    let (plan, shape) = run(&[vec![64; 128], vec![64], vec![64]]);
    assert_eq!(shape.packs, vec![0..1, 1..3]);
    check(&plan, &shape);
}

#[test]
fn a_container_holds_at_most_eight_mib_per_group() {
    let half = 2 * 1024 * 1024;
    let row = vec![2 * half, 2 * half];
    let (plan, shape) = run(&[row.clone(), row.clone(), row]);
    assert_eq!(shape.packs, vec![0..2, 2..3]);
    check(&plan, &shape);
}

#[test]
fn the_extent_width_cap_splits_the_history_evenly() {
    let spec: Vec<_> = (0..40).map(|_| vec![2u64]).collect();
    let (plan, shape) = run(&spec);
    assert_eq!(shape.packs, vec![0..32, 32..40]);
    check(&plan, &shape);
    assert_eq!(addresses(&plan, &shape.packs), vec![0, 192]);
}

#[test]
fn uneven_extent_counts_keep_their_original_range_order() {
    let wide = [128usize, 127];
    let mut spec: Vec<Vec<u64>> = wide.iter().map(|count| vec![2u64; *count]).collect();
    let (plan, shape) = run(&spec);
    assert_eq!(shape.packs, vec![0..1, 1..2]);
    check(&plan, &shape);
    assert_eq!(addresses(&plan, &shape.packs), vec![0, 768]);
    assert_eq!(plan.counts, vec![128, 127]);

    spec = vec![vec![2; 5], vec![2; 5], vec![2; 5], vec![2; 5], vec![2; 4]];
    let (plan, shape) = run(&spec);
    assert_eq!(shape.packs, vec![0..5]);
    check(&plan, &shape);
    assert_eq!(plan.counts.iter().sum::<usize>(), 24);
}

#[test]
fn an_extent_may_use_both_slots_of_a_group() {
    let plan = plan_at(&[vec![6, 6]], &[[0, 2, 4, 6], [1, 2, 4, 7]]);
    let shape = shape(&plan, &generation(), 4, false).expect("packed shape");
    let piece = piece(6);
    assert_eq!(
        shape.lengths[0],
        [piece, piece, 2 * piece, 0, 2 * piece, 0, piece, piece]
    );
    let expected: usize = shape.lengths[0].iter().map(|len| (*len).min(4)).sum();
    assert_eq!(shape.files.len(), expected);
    assert_eq!(
        shape.root,
        root(&plan, &shape.packs, &shape.lengths, &generation())
    );
}

#[test]
fn the_admitted_history_packs_into_sixty_four_files_at_four_lanes() {
    let spec: Vec<_> = (0..64)
        .map(|i| vec![24_680 - i as u64 % 3, 24_680])
        .collect();
    let (plan, shape) = run(&spec);
    assert_eq!(shape.packs, vec![0..32, 32..64]);
    check(&plan, &shape);
    assert_eq!(shape.files.len(), 64);
}
