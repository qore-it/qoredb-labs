use super::*;
use crate::tournament::{
    Action, Fault, Protocol, Refusal, Task, oracle,
    protocol::{Applied, World},
};
use serde_json::json;

mod bound;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Applied8 {
    decisions: [u8; 8],
    receipt_by_id: [u8; 8],
    feed: [Option<(u8, u8)>; 8],
    root: [u8; 8],
}

impl Applied8 {
    fn retry(&self, task_a: Task, task_b: Task, id: usize, action: Action) -> Option<(u8, u8)> {
        let (task, local) = match id {
            0..=3 => (task_a, id),
            4..=7 => (task_b, id - 4),
            _ => return None,
        };
        if task.actions.get(local) != Some(&action) {
            return None;
        }
        let position = *self.receipt_by_id.get(id)?;
        let decision = *self.decisions.get(usize::from(position) - 1)?;
        Some((position, decision))
    }
}

fn extract(total: [u8; 8]) -> Attempt<(Four, Four)> {
    let mut seen = [false; 8];
    let mut order_a = [0; 4];
    let mut order_b = [0; 4];
    let mut na = 0usize;
    let mut nb = 0usize;
    for &id in &total {
        if id >= 8 || seen[id as usize] {
            return Err(Refusal::Invalid);
        }
        seen[id as usize] = true;
        if id < 4 {
            order_a[na] = id;
            na += 1;
        } else {
            order_b[nb] = id - 4;
            nb += 1;
        }
    }
    if na != 4 || nb != 4 {
        return Err(Refusal::Invalid);
    }
    Ok((order_a, order_b))
}

fn interleave(order_a: Four, order_b: Four, pattern: &[u8; 8]) -> [u8; 8] {
    let mut total = [0; 8];
    let mut ia = 0usize;
    let mut ib = 0usize;
    for (i, &pick) in pattern.iter().enumerate() {
        if pick == 0 {
            total[i] = order_a[ia];
            ia += 1;
        } else {
            total[i] = order_b[ib] + 4;
            ib += 1;
        }
    }
    total
}

fn compose_applied(total: [u8; 8], a: Applied, b: Applied) -> Attempt<Applied8> {
    let (order_a, order_b) = extract(total)?;
    let mut local_a = [0usize; 4];
    let mut local_b = [0usize; 4];
    for (pos, &id) in order_a.iter().enumerate() {
        local_a[id as usize] = pos;
    }
    for (pos, &id) in order_b.iter().enumerate() {
        local_b[id as usize] = pos;
    }
    let mut decisions = [0; 8];
    let mut receipt_by_id = [0; 8];
    let mut feed = [None; 8];
    let mut root = [0; 8];
    for (pos, &id) in total.iter().enumerate() {
        receipt_by_id[id as usize] = pos as u8 + 1;
        if id < 4 {
            let local = local_a[id as usize];
            decisions[pos] = a.decisions[local];
            feed[pos] = a.feed[local];
        } else {
            let local = local_b[(id - 4) as usize];
            decisions[pos] = b.decisions[local];
            feed[pos] = b.feed[local].map(|(fid, key)| (fid + 4, key + 4));
        }
    }
    root[..4].copy_from_slice(&a.root);
    root[4..].copy_from_slice(&b.root);
    Ok(Applied8 {
        decisions,
        receipt_by_id,
        feed,
        root,
    })
}

fn verify_pinned_roots(a: Applied, b: Applied, base_a: Four, base_b: Four) -> Result<()> {
    for key in 0..4usize {
        let written_a = a
            .feed
            .iter()
            .flatten()
            .any(|&(_, key_a)| usize::from(key_a) == key);
        let want_a = if written_a { 1 } else { base_a[key] };
        ensure(a.root[key] == want_a, "pinned root A changed")?;
        let written_b = b
            .feed
            .iter()
            .flatten()
            .any(|&(_, key_b)| usize::from(key_b) == key);
        let want_b = if written_b { 1 } else { base_b[key] };
        ensure(b.root[key] == want_b, "pinned root B changed")?;
    }
    Ok(())
}

fn verify_composition(
    total: [u8; 8],
    [a, b]: [Applied; 2],
    [task_a, task_b]: [Task; 2],
    [base_a, base_b]: [Four; 2],
    composed: Applied8,
) -> Result<()> {
    // Execute one eight-key serial history without decomposing its order.
    let mut decisions = [0; 8];
    let mut receipt_by_id = [0; 8];
    let mut feed = [None; 8];
    let mut root = [0; 8];
    root[..4].copy_from_slice(&base_a);
    root[4..].copy_from_slice(&base_b);
    for (pos, &id) in total.iter().enumerate() {
        receipt_by_id[id as usize] = pos as u8 + 1;
        let group = usize::from(id >= 4);
        let action = [task_a, task_b][group].actions[(id % 4) as usize];
        let latest = action.latest << (4 * group);
        let effective = action.effective << (4 * group);
        if root.iter().enumerate().any(|(key, &state)| {
            latest & (1 << key) != 0 && state != 0 || effective & (1 << key) != 0 && state == 1
        }) {
            decisions[pos] = 2;
        } else if let Some(k) = action.write {
            let key = k + 4 * (group as u8);
            if action.insert && root[key as usize] != 0 {
                decisions[pos] = 1;
            } else {
                feed[pos] = Some((id, key));
                root[key as usize] = 1;
            }
        } else {
            decisions[pos] = 3;
        }
    }
    ensure(
        composed.decisions == decisions
            && composed.receipt_by_id == receipt_by_id
            && composed.feed == feed
            && composed.root == root,
        "composed eight-position result differs from ordered groups",
    )?;
    for id in 0..8usize {
        let (task, local) = if id < 4 {
            (task_a, id)
        } else {
            (task_b, id - 4)
        };
        let action = task.actions[local];
        let position = composed.receipt_by_id[id];
        let decision = composed.decisions[usize::from(position) - 1];
        ensure(
            composed.retry(task_a, task_b, id, action) == Some((position, decision)),
            "composed exact retry differs",
        )?;
        let mut changed = action;
        changed.latest ^= 1;
        ensure(
            composed.retry(task_a, task_b, id, changed).is_none(),
            "composed changed retry accepted",
        )?;
        let (source, local_receipt) = if id < 4 {
            (a, a.receipt_by_id[id])
        } else {
            (b, b.receipt_by_id[id - 4])
        };
        ensure(
            composed.decisions[usize::from(position) - 1]
                == source.decisions[usize::from(local_receipt) - 1],
            "composed receipt differs from group receipt",
        )?;
    }
    Ok(())
}

fn duplicate_writes(task: Task) -> bool {
    let mut writes = [false; 4];
    for action in task.actions {
        if let Some(key) = action.write {
            if writes[key as usize] {
                return true;
            }
            writes[key as usize] = true;
        }
    }
    false
}

pub(super) fn check() -> Result<serde_json::Value> {
    let states: [Four; 3] = [[0; 4], [1, 2, 0, 1], [2, 1, 2, 1]];
    let ord = orders();
    let mut table = Vec::with_capacity(3 * 6 * 3 * 24);
    for split in 0..3 {
        for task in FRESH {
            let p = Protocol::compile(task, [1, split, 0, 1, 2, 2, 4, 4])?;
            for &state in &states {
                for &order in &ord {
                    let w = World {
                        early: [0; 4],
                        current: state,
                        order,
                        fault: Fault::LostLeft,
                    };
                    let vote = p.propose(w).map_err(refused)?;
                    let actual = p.install(&vote, w.anchor()).map_err(refused)?;
                    ensure(
                        actual == oracle::replay(task, state, order),
                        "single group replay changed",
                    )?;
                    table.push(actual);
                }
            }
        }
    }
    let lookup = |split: usize, task: usize, state: usize, order: usize| {
        table[((split * 6 + task) * 3 + state) * 24 + order]
    };
    let alt = [0u8, 1, 0, 1, 0, 1, 0, 1];
    let mut compositions = 0u64;
    let mut decisions = 0u64;
    let mut roots = 0u64;
    let mut feeds = 0u64;
    let mut retries = 0u64;
    let mut collision_compositions = 0u64;
    for (ai, &task_a) in FRESH.iter().enumerate() {
        for (bi, &task_b) in FRESH.iter().enumerate() {
            let collides = duplicate_writes(task_a) || duplicate_writes(task_b);
            for split in 0..3 {
                for sa in 0..3 {
                    for sb in 0..3 {
                        for oi in 0..24 {
                            for oj in 0..24 {
                                let total = interleave(ord[oi], ord[oj], &alt);
                                let (order_a, order_b) = extract(total).map_err(refused)?;
                                ensure(
                                    order_a == ord[oi] && order_b == ord[oj],
                                    "interleaving changed group order",
                                )?;
                                let a = lookup(split, ai, sa, oi);
                                let b = lookup(split, bi, sb, oj);
                                let composed = compose_applied(total, a, b).map_err(refused)?;
                                verify_composition(
                                    total,
                                    [a, b],
                                    [task_a, task_b],
                                    [states[sa], states[sb]],
                                    composed,
                                )?;
                                verify_pinned_roots(a, b, states[sa], states[sb])?;
                                compositions += 1;
                                decisions += 8;
                                roots += 8;
                                feeds += 8;
                                retries += 16;
                                if collides {
                                    collision_compositions += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let mut patterns = Vec::with_capacity(70);
    for mask in 0..256u16 {
        if mask.count_ones() != 4 {
            continue;
        }
        let mut pattern = [0u8; 8];
        for (i, slot) in pattern.iter_mut().enumerate() {
            *slot = if mask & (1 << i) != 0 { 1 } else { 0 };
        }
        patterns.push(pattern);
    }
    ensure(patterns.len() == 70, "interleaving count changed")?;
    let mut interleavings = 0u64;
    for (ai, &task_a) in FRESH.iter().enumerate() {
        for (bi, &task_b) in FRESH.iter().enumerate() {
            for split in 0..3 {
                for pattern in &patterns {
                    let total = interleave(ord[2], ord[5], pattern);
                    let a = lookup(split, ai, 0, 2);
                    let b = lookup(split, bi, 1, 5);
                    let composed = compose_applied(total, a, b).map_err(refused)?;
                    verify_composition(
                        total,
                        [a, b],
                        [task_a, task_b],
                        [states[0], states[1]],
                        composed,
                    )?;
                    verify_pinned_roots(a, b, states[0], states[1])?;
                    interleavings += 1;
                }
            }
        }
    }
    let mut deep = 0u64;
    let task_a = FRESH[4];
    let task_b = FRESH[1];
    for pattern in &patterns {
        for oi in 0..24 {
            for oj in 0..24 {
                let total = interleave(ord[oi], ord[oj], pattern);
                let a = lookup(0, 4, 0, oi);
                let b = lookup(0, 1, 2, oj);
                let composed = compose_applied(total, a, b).map_err(refused)?;
                verify_composition(
                    total,
                    [a, b],
                    [task_a, task_b],
                    [states[0], states[2]],
                    composed,
                )?;
                verify_pinned_roots(a, b, states[0], states[2])?;
                deep += 1;
            }
        }
    }
    let (release_states, release_ok, event_sequences, event_checks) = bound::release_checks()?;
    let window = bound::window_checks()?;
    ensure(
        compositions == 6 * 6 * 3 * 3 * 3 * 24 * 24
            && decisions == compositions * 8
            && roots == compositions * 8
            && feeds == compositions * 8
            && retries == compositions * 16
            && collision_compositions > 0
            && interleavings == 6 * 6 * 3 * 70
            && deep == 70 * 24 * 24,
        "composed decision schedule changed",
    )?;
    Ok(json!({
        "tasks": 6,
        "splits": 3,
        "group_pairs": 36,
        "base_states": states.len(),
        "orders": ord.len(),
        "compositions": compositions,
        "decision_checks": decisions,
        "pinned_root_checks": roots,
        "feed_checks": feeds,
        "retry_checks": retries,
        "collision_compositions": collision_compositions,
        "interleavings": interleavings,
        "deep_interleavings": deep,
        "release_states": release_states,
        "released_states": release_ok,
        "event_sequences": event_sequences,
        "event_prefix_checks": event_checks,
        "union_transitions": window.transitions,
        "max_union": window.max_union,
        "window_masks": window.masks,
        "window_accepts_below_cap": window.accepted,
        "ninth_rejected": window.rejected,
        "reset_after_close": window.reset
    }))
}
