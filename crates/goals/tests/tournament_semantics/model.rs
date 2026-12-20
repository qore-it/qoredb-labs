use super::fixtures::{ARITY, Four};
use qoredb_goals::tournament::{Code, Fault, Protocol, Refusal, Task};

const LEFT: [[usize; 2]; 3] = [[0, 1], [0, 2], [0, 3]];
const RIGHT: [[usize; 2]; 3] = [[2, 3], [1, 3], [1, 2]];

#[derive(Debug)]
pub(super) struct Plan {
    pub(super) split: usize,
    pub(super) sources: [u8; 2],
    pub(super) gaps: [u8; 2],
}

#[derive(Clone, Copy, Debug)]
pub(super) struct World {
    pub(super) early: Four,
    pub(super) current: Four,
    pub(super) order: Four,
    pub(super) fault: Fault,
}

pub(super) fn canonical_plan(mut c: Code) -> Option<Plan> {
    if c.iter().zip(ARITY).any(|(&v, max)| v >= max) {
        return None;
    }
    if c[0] == 2 {
        c[3] = 0;
    }
    for i in 0..2 {
        if c[4 + i] == 0 {
            c[6 + i] = 0;
        }
    }
    if c[4] == 0 && c[5] == 0 && c[0] != 2 {
        c[1] = 0;
    }
    Some(Plan {
        split: usize::from(c[1]),
        sources: [c[4], c[5]],
        gaps: [c[6], c[7]],
    })
}

pub(super) fn valid_order(order: Four) -> bool {
    let mut s = order;
    s.sort_unstable();
    s == [0, 1, 2, 3]
}

pub(super) fn valid_world(early: Four, current: Four, order: Four) -> bool {
    valid_order(order)
        && early.iter().all(|&x| x < 3)
        && current.iter().all(|&x| x < 3)
        && early
            .into_iter()
            .zip(current)
            .all(|(a, b)| a == 0 || a == b || (a == 2 && b == 1))
}

pub(super) fn valid_task(task: Task) -> bool {
    task.actions
        .iter()
        .all(|a| a.latest < 16 && a.effective < 16 && a.write.map_or(!a.insert, |k| k < 4))
}

pub(super) fn replay(task: Task, base: Four, order: Four) -> Four {
    let mut events: Vec<(u8, u8)> = base
        .into_iter()
        .enumerate()
        .filter(|(_, state)| *state != 0)
        .map(|(k, state)| (k as u8, if state == 1 { 5 } else { 9 }))
        .collect();
    let exists = |events: &[(u8, u8)], mask: u8, until: u8| {
        events
            .iter()
            .any(|&(k, when)| mask & (1 << k) != 0 && when <= until)
    };
    let mut out = [0u8; 4];
    for (pos, &id) in order.iter().enumerate() {
        let a = task.actions[usize::from(id)];
        if exists(&events, a.latest, u8::MAX) || exists(&events, a.effective, 5) {
            out[pos] = 2;
        } else if let Some(k) = a.write {
            if a.insert && exists(&events, 1 << k, u8::MAX) {
                out[pos] = 1;
            } else {
                events.push((k, 5));
                out[pos] = 0;
            }
        } else {
            out[pos] = 3;
        }
    }
    out
}

pub(super) fn side_keys(split: usize, side: usize) -> [usize; 2] {
    if side == 0 { LEFT[split] } else { RIGHT[split] }
}

pub(super) fn key_code(split: usize, state: Four, side: usize) -> u8 {
    let [i, j] = side_keys(split, side);
    state[i] * 3 + state[j]
}

pub(super) fn scatter(split: usize, raw: [u8; 2]) -> Four {
    let mut state = [0u8; 4];
    for (raw, keys) in raw.into_iter().zip([LEFT[split], RIGHT[split]]) {
        state[keys[0]] = raw / 3;
        state[keys[1]] = raw % 3;
    }
    state
}

pub(super) fn local_verdict(task: Task, split: usize, side: usize, raw: u8, order: Four) -> Four {
    let own = side_keys(split, side);
    let mut state = [0u8; 4];
    state[own[0]] = raw / 3;
    state[own[1]] = raw % 3;
    let mut out = [0u8; 4];
    for (pos, &id) in order.iter().enumerate() {
        let a = task.actions[usize::from(id)];
        let conflict = own.iter().any(|&i| {
            let bit = 1u8 << i;
            (a.latest & bit != 0 && state[i] != 0) || (a.effective & bit != 0 && state[i] == 1)
        });
        if conflict {
            out[pos] = 2;
            continue;
        }
        match a.write {
            Some(k) if own.contains(&usize::from(k)) => {
                let k = usize::from(k);
                if a.insert && state[k] != 0 {
                    out[pos] = 1;
                } else {
                    state[k] = 1;
                    out[pos] = 0;
                }
            }
            Some(_) => out[pos] = 0,
            None => out[pos] = 3,
        }
    }
    out
}

enum Fact {
    Fixed(u8),
    Verdicts(Four),
}

fn source_fact(task: Task, plan: &Plan, side: usize, world: World) -> Option<Fact> {
    let split = plan.split;
    let source = plan.sources[side];
    let gap = plan.gaps[side];
    let World {
        early,
        current,
        order,
        fault,
    } = world;
    let changed = early != current || fault == Fault::Reterm;
    let lost = matches!((fault, side), (Fault::LostLeft, 0) | (Fault::LostRight, 1));
    let available = !lost || source == 0;
    let primary = available.then(|| key_code(split, current, side));
    let private = available.then(|| key_code(split, early, side));
    let before = matches!(source, 2 | 3);
    let mut raw = if before {
        if changed { None } else { private }
    } else {
        primary
    };
    if raw.is_none() {
        raw = match gap {
            0 => None,
            1 => private,
            2 => primary,
            3 => {
                let mut base = early;
                for i in 0..4 {
                    if early[i] != current[i] {
                        base[i] = current[i];
                    }
                }
                Some(key_code(split, base, side))
            }
            4 => Some(key_code(split, current, side)),
            _ => unreachable!("grammar"),
        };
    }
    let raw = raw?;
    Some(match source {
        0..=2 => Fact::Fixed(raw),
        3 => Fact::Fixed(raw),
        4 => Fact::Verdicts(local_verdict(task, split, side, raw, order)),
        _ => unreachable!("grammar"),
    })
}

pub(super) fn expected(task: Task, plan: &Plan, world: World) -> Result<Four, Refusal> {
    let World {
        early,
        current,
        order,
        fault,
    } = world;
    if !valid_world(early, current, order) {
        return Err(Refusal::Invalid);
    }
    match fault {
        Fault::Revoked => return Err(Refusal::Revoked),
        Fault::MissingInput => return Err(Refusal::MissingInput),
        _ => {}
    }
    let f0 = source_fact(task, plan, 0, world).ok_or(Refusal::Unavailable)?;
    let f1 = source_fact(task, plan, 1, world).ok_or(Refusal::Unavailable)?;
    let options = |side: usize, fact: &Fact| -> Vec<u8> {
        match fact {
            Fact::Fixed(raw) => vec![*raw],
            Fact::Verdicts(v) => (0u8..9)
                .filter(|&raw| local_verdict(task, plan.split, side, raw, order) == *v)
                .collect(),
        }
    };
    let (set0, set1) = (options(0, &f0), options(1, &f1));
    let mut result = None;
    for &r0 in &set0 {
        for &r1 in &set1 {
            let d = replay(task, scatter(plan.split, [r0, r1]), order);
            if result.is_some_and(|old| old != d) {
                return Err(Refusal::Ambiguous);
            }
            result = Some(d);
        }
    }
    result.ok_or(Refusal::Ambiguous)
}

pub(super) fn check(
    task: Task,
    protocol: &Protocol,
    plan: &Plan,
    code: Code,
    world: World,
) -> Result<Four, Refusal> {
    let want = expected(task, plan, world);
    let got = protocol.decide(world.early, world.current, world.order, world.fault);
    assert_eq!(
        got, want,
        "task={} code={code:?} early={:?} current={:?} order={:?} fault={:?}",
        task.name, world.early, world.current, world.order, world.fault
    );
    got
}

pub(super) fn compile(task: Task, code: Code) -> (Protocol, Plan) {
    let protocol = Protocol::compile(task, code).expect("valid protocol");
    let plan = canonical_plan(code).expect("valid code");
    (protocol, plan)
}
