//! Finite enumerations for Pitch: exhaustive cold rank insertions compared
//! with independent occupancy transitions, max-leaf tightness, regular
//! vacancies and the available-vacancy counterexample.

#[path = "finite/grid.rs"]
mod grid;
#[path = "finite/leaves.rs"]
mod leaves;
#[path = "finite/model.rs"]
mod model;
#[path = "finite/scope.rs"]
mod scope;
#[path = "finite/vacancies.rs"]
mod vacancies;

use serde_json::{Value, json};

const B_VALUES: [usize; 4] = [2, 3, 4, 5];
const D_VALUES: [usize; 3] = [1, 2, 3];
const CAP: usize = 24;

fn grid_value(grid: &grid::GridReport) -> Value {
    json!({
        "b": grid.b, "d": grid.d, "cap": grid.cap,
        "levels": grid.levels.iter().map(|level| json!({
            "n": level.n, "states": level.states, "max_leaves": level.max_leaves
        })).collect::<Vec<_>>(),
        "states": grid.states,
        "rank_transitions": grid.rank_transitions,
        "permutation_checks": grid.permutation_checks,
        "member_checks": grid.member_checks,
        "gap_checks": grid.gap_checks,
        "unsorted_slot_states": grid.unsorted_states,
        "first_partial_states": grid.first_partial_states,
        "last_partial_states": grid.last_partial_states,
        "both_ends_partial_states": grid.both_ends_partial_states,
        "pass_carry": grid.pass_carry,
        "pass_birth": grid.pass_birth,
        "free_rooms": grid.free_rooms,
        "left_carries": grid.left_carries,
        "right_carries": grid.right_carries,
        "ties_right": grid.ties,
        "births": grid.births,
        "pass_incoming": grid.pass_incoming,
        "max_changed_slots": grid.max_changed_slots,
        "max_carry_changed_slots": grid.max_carry_changed_slots,
        "max_birth_changed_slots": grid.max_birth_changed_slots,
        "max_crossed_cuts": grid.max_crossed_cuts,
        "max_births_on_path": grid.max_births_path,
        "witnesses": grid.witnesses
    })
}

pub fn verify() -> Value {
    let mut grids = Vec::new();
    for b in B_VALUES {
        for d in D_VALUES {
            let grid = grid::run_grid(b, d, CAP);
            assert!(grid.left_carries > 0, "left carry observed");
            assert!(grid.right_carries > 0, "right carry observed");
            assert!(grid.births > 0, "birth observed");
            assert!(grid.pass_incoming > 0, "pass-incoming observed");
            assert!(grid.pass_carry > 0, "carry pass-incoming observed");
            assert!(grid.pass_birth > 0, "birth pass-incoming observed");
            assert_eq!(grid.permutation_checks, grid.rank_transitions);
            assert!(grid.first_partial_states > 0, "first partial observed");
            assert!(grid.last_partial_states > 0, "last partial observed");
            assert!(
                grid.both_ends_partial_states > 0,
                "both-end partial observed"
            );
            assert!(grid.max_changed_slots <= d + 1, "changed slot bound");
            assert!(grid.max_carry_changed_slots <= d + 1);
            assert!(grid.max_birth_changed_slots <= 2 && 2 <= d + 1);
            assert!(grid.max_crossed_cuts <= d);
            assert!(grid.unsorted_states > 0, "arbitrary physical slot order");
            grids.push(grid);
        }
    }
    assert!(grids.iter().any(|grid| grid.ties > 0), "equal-distance tie");
    assert!(
        grids.iter().any(|grid| grid.max_births_path >= 2),
        "repeated births"
    );
    let totals = json!({
        "grids": grids.len(),
        "states": grids.iter().map(|g| g.states).sum::<u64>(),
        "rank_transitions": grids.iter().map(|g| g.rank_transitions).sum::<u64>(),
        "permutation_checks": grids.iter().map(|g| g.permutation_checks).sum::<u64>(),
        "member_checks": grids.iter().map(|g| g.member_checks).sum::<u64>(),
        "gap_checks": grids.iter().map(|g| g.gap_checks).sum::<u64>(),
        "first_partial_states": grids.iter().map(|g| g.first_partial_states).sum::<u64>(),
        "last_partial_states": grids.iter().map(|g| g.last_partial_states).sum::<u64>(),
        "both_ends_partial_states": grids.iter().map(|g| g.both_ends_partial_states).sum::<u64>(),
        "left_carries": grids.iter().map(|g| g.left_carries).sum::<u64>(),
        "right_carries": grids.iter().map(|g| g.right_carries).sum::<u64>(),
        "ties_right": grids.iter().map(|g| g.ties).sum::<u64>(),
        "births": grids.iter().map(|g| g.births).sum::<u64>(),
        "pass_incoming": grids.iter().map(|g| g.pass_incoming).sum::<u64>(),
        "pass_carry": grids.iter().map(|g| g.pass_carry).sum::<u64>(),
        "pass_birth": grids.iter().map(|g| g.pass_birth).sum::<u64>(),
        "max_changed_slots": grids.iter().map(|g| g.max_changed_slots).max().unwrap_or(0),
        "max_crossed_cuts": grids.iter().map(|g| g.max_crossed_cuts).max().unwrap_or(0),
        "max_births_on_path": grids.iter().map(|g| g.max_births_path).max().unwrap_or(0),
        "unsorted_slot_states": grids.iter().map(|g| g.unsorted_states).sum::<u64>()
    });
    let max_leaves = leaves::report(&grids);
    let counterexample = grid::counterexample();
    let regular = vacancies::report();
    let values: Vec<Value> = grids.iter().map(grid_value).collect();
    json!({
        "model": "ordered leaves with capacity b, cuts as current minima, radius d; arbitrary physical slot order",
        "b_values": B_VALUES,
        "d_values": D_VALUES,
        "cap": CAP,
        "grids": values,
        "totals": totals,
        "max_leaves_tightness": max_leaves,
        "counterexample_ignoring_available_vacancy": counterexample,
        "regular_vacancies": regular,
        "all_checks": true,
        "limits": [
            "exhaustive only on the listed b=2..5, d=1..3 grids and n<=CAP",
            "occupancy classes deduplicated; one arbitrary physical-slot representative per class, with unsorted-slot states observed",
            "cold insertions only; no hot buffer modeled",
            "opaque key space is rank-abstract; no byte encoding or 16-byte name layout is modeled",
            "spacing alone can be slack; the fixed-first formula matches all finite maxima",
            "regular vacancies and the available-vacancy counterexample are explicit finite constructions, not scale or deployment evidence"
        ]
    })
}
