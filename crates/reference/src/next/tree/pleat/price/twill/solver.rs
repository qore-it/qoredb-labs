//! One home. A run starts with a full frame, then uses that same base
//! for zero to three replacements. Each read belongs to the version
//! selected *before* the publication that may overwrite it.
mod tests;

#[derive(Clone, Copy, Debug)]
pub(super) struct Step {
    pub phase: usize,
    pub reads: [u64; 2],
    pub sizes: [Option<u64>; 4],
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Goal {
    First,
    Last,
    Joint,
}

impl Goal {
    fn key(self, [a, b]: [u64; 2]) -> (u64, u64) {
        match self {
            Self::First => (a, b),
            Self::Last => (b, a),
            Self::Joint => (a.checked_add(b).unwrap(), a),
        }
    }
}

#[derive(Debug)]
pub(super) struct Plan {
    pub ages: Vec<usize>,
    pub costs: [u64; 2],
}

// Extend a prefix by one segment. The boundary cost has already
// charged all later reads of the last image, including across phases.
fn segment(steps: &[Step], mut cost: [u64; 2]) -> Option<[u64; 2]> {
    let base = steps[0].sizes[0]?;
    for (age, step) in steps.iter().enumerate() {
        let record = step.sizes[age]?;
        let input = record.checked_add(if age == 0 { 0 } else { base }).unwrap();
        for (amount, n) in cost.iter_mut().zip(step.reads) {
            *amount = amount.checked_add(input.checked_mul(n).unwrap()).unwrap();
        }
        let written = &mut cost[step.phase];
        *written = written.checked_add(record.checked_mul(2).unwrap()).unwrap();
    }
    Some(cost)
}

pub(super) fn solve(steps: &[Step], goal: Goal) -> Plan {
    let mut best = vec![[0, 0]; steps.len() + 1];
    let mut starts = vec![0; steps.len() + 1];
    for end in 1..=steps.len() {
        let step = &steps[end - 1];
        assert!(step.phase < 2 && step.sizes[0].is_some_and(|n| n > 0));
        assert!(step.phase == 0 || step.reads[0] == 0);
        assert!(end == 1 || steps[end - 2].phase <= step.phase);
        let (cost, start) = (end.saturating_sub(4)..end)
            .filter_map(|start| segment(&steps[start..end], best[start]).map(|cost| (cost, start)))
            .min_by_key(|&(cost, start)| (goal.key(cost), start))
            .expect("a full replacement is always available");
        best[end] = cost;
        starts[end] = start;
    }
    let mut ages = vec![0; steps.len()];
    let mut end = steps.len();
    while end > 0 {
        let start = starts[end];
        for (age, dest) in ages[start..end].iter_mut().enumerate() {
            *dest = age;
        }
        end = start;
    }
    Plan {
        ages,
        costs: best[steps.len()],
    }
}
