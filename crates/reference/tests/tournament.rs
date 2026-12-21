//! Real-engine differential checks for the six tournament tasks and four safe families.
//!
//! These histories are fresh: they use the new task actions, variant payloads and
//! times, and mixed parent/order states. Earlier preorder cases are not repeated.

#[path = "tournament/support.rs"]
mod support;

#[path = "tournament/extra.rs"]
mod extra;

#[path = "tournament/obligations.rs"]
mod obligations;

#[path = "tournament/choice.rs"]
mod choice;

use qoredb_goals::tournament::{CONTROLS, TASKS};
use support::run_case;

#[test]
fn declared_tasks_and_controls_are_well_formed() {
    assert_eq!(TASKS.len(), 6);
    assert_eq!(CONTROLS.len(), 4);
    let mut names = std::collections::BTreeSet::new();
    for task in TASKS {
        assert!(!task.name.is_empty());
        assert!(names.insert(task.name), "duplicate task name {}", task.name);
        for action in task.actions {
            if let Some(write) = action.write {
                assert!(usize::from(write) < 4);
            }
        }
    }
}

#[test]
fn focus_new_tasks_match_real_certification_and_family_controls() {
    let state_table = [
        [1, 0, 2, 0],
        [2, 1, 0, 1],
        [0, 2, 1, 2],
        [1, 2, 2, 0],
        [2, 2, 0, 1],
        [1, 0, 2, 2],
    ];
    let order_table = [
        [0, 1, 2, 3],
        [3, 2, 1, 0],
        [1, 3, 0, 2],
        [2, 0, 3, 1],
        [3, 0, 1, 2],
        [0, 2, 3, 1],
    ];
    let mut failures = vec![];
    for task_index in 3..6 {
        let task = TASKS[task_index];
        for case in 0..6 {
            let states = state_table[case];
            let order = order_table[(case + task_index) % order_table.len()];
            let variant = (task_index * 3 + case) % 6;
            if let Err(error) = run_case(task, states, order, variant, None) {
                failures.push(format!("{} case {case}: {error}", task.name));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} focused new-task history(ies) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn earlier_tasks_fresh_mixed_history_smoke() {
    let cases = [
        ([2, 0, 1, 2], [1, 2, 0, 3], 0),
        ([0, 1, 2, 1], [3, 0, 2, 1], 1),
        ([1, 2, 0, 0], [2, 3, 1, 0], 2),
    ];
    let mut failures = vec![];
    for (task_index, (states, order, variant)) in cases.into_iter().enumerate() {
        let task = TASKS[task_index];
        if let Err(error) = run_case(task, states, order, variant, None) {
            failures.push(format!("{} case {task_index}: {error}", task.name));
        }
    }
    assert!(
        failures.is_empty(),
        "{} earlier-task smoke history(ies) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn single_voter_isolation_preserves_new_task_decisions() {
    let cases = [
        (3, [2, 0, 1, 1], [0, 2, 3, 1], 1, 1u8),
        (4, [1, 2, 0, 2], [3, 1, 0, 2], 2, 2u8),
        (5, [0, 2, 2, 1], [2, 0, 1, 3], 0, 4u8),
    ];
    let mut failures = vec![];
    for (task_index, states, order, variant, mask) in cases {
        let task = TASKS[task_index];
        if let Err(error) = run_case(task, states, order, variant, Some(mask)) {
            failures.push(format!("{} mask {mask}: {error}", task.name));
        }
    }
    assert!(
        failures.is_empty(),
        "{} isolated-voter history(ies) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn real_dependent_choice_after_pinned_read() {
    let mut failures = vec![];
    for (present, variant) in [(false, 0usize), (true, 1usize)] {
        if let Err(error) = extra::dependent_choice(present, variant) {
            failures.push(format!("present={present} v{variant}: {error}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} dependent-choice history(ies) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn stale_policy_is_refused_by_real_engine() {
    if let Err(error) = extra::stale_policy_challenge() {
        panic!("stale policy challenge failed: {error}");
    }
}

#[test]
fn fresh_obligations_recipes_match_real_histories() {
    if let Err(error) = obligations::fresh_suite() {
        panic!("fresh obligations suite failed: {error}");
    }
}

#[test]
fn real_dependent_caller_selects_after_reply() {
    if let Err(error) = obligations::dependent_caller() {
        panic!("dependent caller challenge failed: {error}");
    }
}
