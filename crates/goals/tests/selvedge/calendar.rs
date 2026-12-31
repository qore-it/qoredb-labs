//! Decisions at daily cuts. An age is a number of days, not a count of names.
use serde_json::{Value, json};
use std::collections::VecDeque;

#[derive(Debug)]
pub struct Plan {
    pub costs: Vec<u128>,
    pub ends: Vec<u128>,
    pub ages: Vec<u128>,
    pub synchronous: u128,
}

impl Plan {
    pub fn total(&self) -> u128 {
        self.costs.iter().sum()
    }
    pub fn report(&self) -> Value {
        json!({"limits":self.ends,"ages":self.ages,"daily":self.costs,
            "folds":self.total(),"synchronous":self.synchronous})
    }
}

// At cut i, consider the last j days. At least A minus the number of
// resets during each suffix have survived that suffix. Telescoping
// gives a lower bound on the prefix count using only *earlier* floors.
fn certificate(arenas: u128, caps: &[u128]) -> Vec<u128> {
    let mut through = vec![0];
    for (i, &limit) in caps.iter().enumerate() {
        let mut required = through[i];
        let mut sum = 0;
        for j in 1..=i + 1 {
            sum += through[i + 1 - j];
            let width = j as u128;
            let bound = (width * arenas + sum).saturating_sub(limit).div_ceil(width);
            required = required.max(bound);
        }
        through.push(required);
    }
    through
}

// Realize the prefix lower bounds. The queue holds runs of equal
// last-fold dates. Even the largest histories need no per-arena array.
pub fn schedule(arenas: u128, caps: &[u128]) -> Plan {
    assert!(arenas > 0);
    let mut queue = VecDeque::from([(0, arenas)]);
    let lower = certificate(arenas, caps);
    let (mut age, mut paid, mut sync_age, mut synchronous) = (0, 0, 0, 0);
    let (mut costs, mut ages) = (vec![], vec![]);
    for (i, &limit) in caps.iter().enumerate() {
        let day = i as u128 + 1;
        age += arenas;
        let mut work = 0;
        while age > limit {
            let (then, count) = queue.pop_front().unwrap();
            let gap = day - then;
            let take = count.min((age - limit).div_ceil(gap));
            age -= take * gap;
            work += take;
            if take < count {
                queue.push_front((then, count - take));
            }
        }
        if work != 0 {
            queue.push_back((day, work));
        }
        assert_eq!(queue.iter().map(|(t, n)| (day - t) * n).sum::<u128>(), age);
        assert_eq!(queue.iter().map(|(_, n)| n).sum::<u128>(), arenas);
        paid += work;
        assert_eq!(paid, lower[i + 1]);
        costs.push(work);
        ages.push(age);
        sync_age += arenas;
        if sync_age > limit {
            sync_age = 0;
            synchronous += arenas;
        }
    }
    assert!(paid <= synchronous);
    Plan {
        costs,
        ends: caps.to_vec(),
        ages,
        synchronous,
    }
}
