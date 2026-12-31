use super::{Goal, Step, solve};

fn step(phase: usize, reads: [u64; 2], base: u64, patches: [Option<u64>; 3]) -> Step {
    Step {
        phase,
        reads,
        sizes: [Some(base), patches[0], patches[1], patches[2]],
    }
}

// Independent cost model: output is twice the selected record; each cold
// reader pays the selected record plus the old full base when age > 0.
fn cost(steps: &[Step], ages: &[usize]) -> [u64; 2] {
    let mut costs = [0u64; 2];
    let mut anchor = 0;
    for (s, &age) in steps.iter().zip(ages) {
        let selected = s.sizes[age].expect("selected size must be present");
        let base = if age == 0 {
            anchor = selected;
            0
        } else {
            anchor
        };
        costs[s.phase] += 2 * selected;
        for (total, reads) in costs.iter_mut().zip(s.reads) {
            *total += reads * (selected + base);
        }
    }
    costs
}

// Independent legality: first write is age 0; resets are always legal;
// age d > 0 needs the prior chosen age to be d - 1 and its size present.
fn legal(steps: &[Step], ages: &[usize]) -> bool {
    if steps.len() != ages.len() {
        return false;
    }
    let mut prior = None;
    for (s, &age) in steps.iter().zip(ages) {
        if age > 3 || s.sizes[age].is_none() {
            return false;
        }
        match prior {
            None => {
                if age != 0 {
                    return false;
                }
            }
            Some(p) => {
                if age != 0 && (p >= 3 || age != p + 1) {
                    return false;
                }
            }
        }
        prior = Some(age);
    }
    true
}

fn key(cost: [u64; 2], goal: Goal) -> [u64; 3] {
    match goal {
        Goal::First => [cost[0], cost[1], 0],
        Goal::Last => [cost[1], cost[0], 0],
        // Sum then phase 0; phase 1 is then fixed by the sum.
        Goal::Joint => [cost[0] + cost[1], cost[0], cost[1]],
    }
}

// Enumerate every reachable age sequence independently of the solver.
fn best_costs(
    steps: &[Step],
    index: usize,
    prior: Option<usize>,
    ages: &mut Vec<usize>,
    best: &mut [[u64; 2]; 3],
) {
    if index == steps.len() {
        let c = cost(steps, ages);
        for (g, goal) in [Goal::First, Goal::Last, Goal::Joint]
            .into_iter()
            .enumerate()
        {
            if key(c, goal) < key(best[g], goal) {
                best[g] = c;
            }
        }
        return;
    }
    let s = &steps[index];
    let mut candidates = [0usize; 2];
    let mut count = 0;
    candidates[count] = 0;
    count += 1;
    if let Some(p) = prior
        && p < 3
    {
        candidates[count] = p + 1;
        count += 1;
    }
    for &age in &candidates[..count] {
        if s.sizes[age].is_some() {
            ages.push(age);
            best_costs(steps, index + 1, Some(age), ages, best);
            ages.pop();
        }
    }
}

fn check_all_goals(steps: &[Step]) {
    let mut expected = [[u64::MAX / 4; 2]; 3];
    best_costs(
        steps,
        0,
        None,
        &mut Vec::with_capacity(steps.len()),
        &mut expected,
    );
    for (index, goal) in [Goal::First, Goal::Last, Goal::Joint]
        .into_iter()
        .enumerate()
    {
        let plan = solve(steps, goal);
        assert_eq!(
            plan.ages.len(),
            steps.len(),
            "wrong length for {steps:?} {goal:?}"
        );
        assert!(
            legal(steps, &plan.ages),
            "illegal plan {:?} for {steps:?} {goal:?}",
            plan.ages
        );
        assert_eq!(
            plan.costs,
            cost(steps, &plan.ages),
            "bad reported costs for {steps:?}"
        );
        assert_eq!(
            key(plan.costs, goal),
            key(expected[index], goal),
            "non-optimal plan {:?} for {steps:?} {goal:?}",
            plan.ages
        );
    }
}

#[test]
fn forced_first_write_and_gapped_early_patch() {
    let first = [step(0, [3, 2], 10, [Some(8), Some(6), Some(4)])];
    let plan = solve(&first, Goal::First);
    assert_eq!(plan.ages, vec![0]);
    assert_eq!(plan.costs, [50, 20]);
    check_all_goals(&first);

    // Age 1 is absent after the forced age 0, so ages 2 and 3 stay unreachable.
    let gapped = [
        step(0, [1, 0], 10, [Some(8), None, None]),
        step(0, [0, 1], 10, [None, Some(3), Some(1)]),
    ];
    check_all_goals(&gapped);
    for goal in [Goal::First, Goal::Last, Goal::Joint] {
        let plan = solve(&gapped, goal);
        assert_eq!(plan.ages, vec![0, 0]);
    }
}

#[test]
fn forced_refresh_after_three_differentials() {
    let sizes = [Some(8), Some(6), Some(4)];
    let steps: Vec<Step> = (0..5).map(|_| step(0, [0, 0], 10, sizes)).collect();
    check_all_goals(&steps);
    let plan = solve(&steps, Goal::First);
    assert_eq!(plan.ages.iter().filter(|&&a| a == 0).count(), 2);
    assert_eq!(plan.costs, [76, 0]);
}

#[test]
fn separable_minima_and_greedy_counterexamples() {
    // Phase 0 prefers age 1 (output 12 versus 20); phase 1 prefers age 0
    // (one cold read costs 10 versus 16 with the old full base).
    let split = [
        step(0, [0, 0], 10, [Some(8), None, None]),
        step(0, [0, 1], 10, [Some(6), None, None]),
    ];
    check_all_goals(&split);
    let first = solve(&split, Goal::First);
    let last = solve(&split, Goal::Last);
    assert_eq!(first.ages, vec![0, 1]);
    assert_eq!(first.costs, [32, 16]);
    assert_eq!(last.ages, vec![0, 0]);
    assert_eq!(last.costs, [40, 10]);
    let joint = solve(&split, Goal::Joint);
    assert_eq!(joint.ages, vec![0, 1]);
    assert_eq!(joint.costs, [32, 16]);

    // Greedy smallest selected record chooses age 1 (8 < 10), but its cold
    // read pays 8 + 10 = 18: total 16 + 18 = 34 against age 0's 20 + 10 = 30.
    let greedy = [
        step(0, [0, 0], 10, [Some(8), None, None]),
        step(0, [1, 0], 10, [Some(8), None, None]),
    ];
    check_all_goals(&greedy);
    let plan = solve(&greedy, Goal::Joint);
    assert_eq!(plan.ages, vec![0, 0]);
    assert_eq!(plan.costs, [50, 0]);
    assert_eq!(cost(&greedy, &[0, 1]), [54, 0]);
}

#[test]
fn charged_read_is_of_the_anchor_not_the_new_logical_image() {
    check_all_goals(&[]);
    let changing = [
        step(0, [0, 0], 10, [None; 3]),
        step(0, [0, 0], 80, [Some(4), None, None]),
        step(1, [0, 2], 70, [Some(6), Some(3), None]),
    ];
    check_all_goals(&changing);
    let plan = solve(&changing, Goal::Joint);
    assert_eq!(plan.ages, [0, 1, 2]);
    assert_eq!(plan.costs, [28, 32]);
}

#[test]
fn exhaustive_two_version_bases_patches_and_reads() {
    let bases = [7u64, 11];
    let patch_options = [None, Some(2), Some(8), Some(13)];
    let mut patterns = Vec::new();
    for &p0 in &patch_options {
        for &p1 in &patch_options {
            for &p2 in &patch_options {
                patterns.push([p0, p1, p2]);
            }
        }
    }
    // Valid read shapes: no reads; surviving phase-0 both phases; phase
    // transition; phase-1 only.
    let variants = [
        (0usize, [1u64, 0], 0usize, [2u64, 1]),
        (0, [0, 0], 0, [0, 0]),
        (0, [1, 2], 1, [0, 1]),
        (1, [0, 2], 1, [0, 1]),
    ];
    for &(ph0, r0, ph1, r1) in &variants {
        for &b0 in &bases {
            for &b1 in &bases {
                for &p0 in &patterns {
                    for &p1 in &patterns {
                        let steps = [step(ph0, r0, b0, p0), step(ph1, r1, b1, p1)];
                        check_all_goals(&steps);
                    }
                }
            }
        }
    }
}

#[test]
fn exhaustive_five_version_gaps_and_forced_refresh() {
    let mut patterns = Vec::new();
    for mask in 0u8..8 {
        patterns.push([
            if mask & 1 != 0 { Some(8) } else { None },
            if mask & 2 != 0 { Some(6) } else { None },
            if mask & 4 != 0 { Some(4) } else { None },
        ]);
    }
    let phases = [0usize, 0, 1, 1, 1];
    let reads = [[1u64, 0], [2, 3], [0, 1], [0, 2], [0, 3]];
    for mask in 0..(1usize << 15) {
        let steps: [Step; 5] = std::array::from_fn(|i| {
            let index = (mask >> (3 * i)) & 7;
            step(phases[i], reads[i], [8, 17, 10, 21, 9][i], patterns[index])
        });
        check_all_goals(&steps);
    }
}
