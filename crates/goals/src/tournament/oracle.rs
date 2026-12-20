//! Independent serial replay of the original predicates, never the proposal's verdicts.
use super::{protocol::Applied, *};

pub(super) fn replay(task: Task, base: Four, order: Four) -> Applied {
    let mut history = [None; 8];
    for (i, v) in base.into_iter().enumerate() {
        if v != 0 {
            history[i] = Some((i as u8, if v == 1 { 5 } else { 9 }));
        }
    }
    let mut decisions = [0; 4];
    let mut receipt_by_id = [0; 4];
    let mut feed = [None; 4];
    for (i, &id) in order.iter().enumerate() {
        let input = task.actions[id as usize];
        let exists = |mask: u8, until: u8| {
            history
                .iter()
                .flatten()
                .any(|&(key, time)| mask & (1 << key) != 0 && time <= until)
        };
        receipt_by_id[id as usize] = i as u8 + 1;
        if exists(input.latest, 9) || exists(input.effective, 5) {
            decisions[i] = 2;
        } else if let Some(k) = input.write {
            if input.insert && exists(1 << k, 9) {
                decisions[i] = 1;
            } else {
                feed[i] = Some((id, k));
                history[4 + i] = Some((k, 5));
            }
        } else {
            decisions[i] = 3;
        }
    }
    let root = std::array::from_fn(|i| {
        history
            .iter()
            .flatten()
            .filter(|(k, _)| usize::from(*k) == i)
            .map(|&(_, time)| time)
            .min()
            .map_or(0, |t| if t <= 5 { 1 } else { 2 })
    });
    Applied {
        decisions,
        receipt_by_id,
        feed,
        root,
    }
}

pub(super) fn state(mut n: usize) -> Four {
    std::array::from_fn(|_| {
        let d = n % 3;
        n /= 3;
        d as u8
    })
}
