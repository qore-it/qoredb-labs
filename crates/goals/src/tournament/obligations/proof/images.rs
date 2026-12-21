use super::*;
use crate::tournament::{
    Fault, Protocol, Refusal, Task,
    machine::LEFT,
    oracle,
    protocol::{Anchor, Applied, World},
};
use serde_json::json;

mod boundary;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Image {
    owner: u8,
    split: u8,
    task: Task,
    fields: bool,
    parent: u64,
    epoch: u64,
    cut: Four,
    order: Four,
    decisions: Four,
    feed: [Option<(u8, u8)>; 4],
    root: Four,
    digest: u64,
}

impl Image {
    fn digest(&self) -> u64 {
        let mut h = mix(
            DIGEST_SEED,
            &[self.owner, self.split, u8::from(self.fields)],
        );
        h = mix(h, self.task.name.as_bytes());
        for action in self.task.actions {
            h = mix(
                h,
                &[
                    action.latest,
                    action.effective,
                    action.write.unwrap_or(255),
                    u8::from(action.insert),
                ],
            );
        }
        h = mix(h, &self.parent.to_be_bytes());
        h = mix(h, &self.epoch.to_be_bytes());
        h = mix(h, &self.cut);
        h = mix(h, &self.order);
        h = mix(h, &self.decisions);
        for entry in self.feed {
            h = mix(
                h,
                &[
                    entry.map_or(255, |(id, _)| id),
                    entry.map_or(255, |(_, key)| key),
                ],
            );
        }
        mix(h, &self.root)
    }

    fn sealed(mut self) -> Self {
        self.digest = self.digest();
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    task: Task,
    split: u8,
    parent: u64,
    epoch: u64,
    cut: Four,
    order: Four,
    decisions: Four,
    fields: bool,
}

fn prepare(id: Identity, owner: u8, mask: u8) -> Result<Image> {
    let mut root = std::array::from_fn(|i| {
        if owned(id.split as usize, owner, i as u8) {
            id.cut[i]
        } else {
            0
        }
    });
    let mut feed = [None; 4];
    for (i, entry) in feed.iter_mut().enumerate() {
        if mask & (1 << i) != 0 {
            let request = id.order[i];
            let key = id.task.actions[request as usize]
                .write
                .ok_or_else(|| refused(Refusal::Invalid))?;
            ensure(
                owned(id.split as usize, owner, key) && id.decisions[i] == 0,
                "non-owner effect",
            )?;
            root[key as usize] = 1;
            *entry = Some((request, key));
        }
    }
    Ok(Image {
        owner,
        split: id.split,
        task: id.task,
        fields: id.fields,
        parent: id.parent,
        epoch: id.epoch,
        cut: id.cut,
        order: id.order,
        decisions: id.decisions,
        feed,
        root,
        digest: 0,
    }
    .sealed())
}

fn owned(split: usize, owner: u8, key: u8) -> bool {
    let left = LEFT[split].contains(&usize::from(key));
    if owner == 0 { left } else { !left }
}

fn identity(
    task: Task,
    split: usize,
    anchor: Anchor,
    order: Four,
    decisions: Four,
    fields: bool,
) -> Identity {
    Identity {
        task,
        split: split as u8,
        parent: anchor.parent,
        epoch: anchor.epoch,
        cut: anchor.cut,
        order,
        decisions,
        fields,
    }
}

fn image(
    task: Task,
    split: usize,
    anchor: Anchor,
    order: Four,
    truth: Applied,
    owner: u8,
) -> Image {
    let mask = truth
        .feed
        .iter()
        .enumerate()
        .filter(|(_, f)| f.is_some_and(|(_, k)| owned(split, owner, k)))
        .fold(0, |bits, (i, _)| bits | (1 << i));
    prepare(
        identity(task, split, anchor, order, truth.decisions, false),
        owner,
        mask,
    )
    .expect("oracle owner image")
}

fn install(expected: Identity, first: Option<Image>, second: Option<Image>) -> Attempt<Applied> {
    if expected.fields {
        return Err(Refusal::Unbound);
    }
    let first = first.ok_or(Refusal::Unbound)?;
    let second = second.ok_or(Refusal::Unbound)?;
    for img in [first, second] {
        if img.digest != img.digest()
            || img.task != expected.task
            || img.split != expected.split
            || img.fields
            || img.parent != expected.parent
            || img.epoch != expected.epoch
            || img.cut != expected.cut
            || img.order != expected.order
            || img.decisions != expected.decisions
        {
            return Err(Refusal::Unbound);
        }
    }
    if !((first.owner == 0 && second.owner == 1) || (first.owner == 1 && second.owner == 0)) {
        return Err(Refusal::Unbound);
    }
    let left = if first.owner == 0 { first } else { second };
    let right = if first.owner == 1 { first } else { second };
    let anchor = Anchor {
        parent: expected.parent,
        epoch: expected.epoch,
        cut: expected.cut,
    };
    let check = apply(expected.task, anchor, expected.order, expected.decisions)
        .map_err(|_| Refusal::Unbound)?;
    for (owner, img) in [(0u8, left), (1u8, right)] {
        for key in 0..4u8 {
            let want = if owned(expected.split as usize, owner, key) {
                check.root[key as usize]
            } else {
                0
            };
            if img.root[key as usize] != want {
                return Err(Refusal::Unbound);
            }
        }
        for i in 0..4 {
            let want = check.feed[i].filter(|&(_, key)| owned(expected.split as usize, owner, key));
            if img.feed[i] != want {
                return Err(Refusal::Unbound);
            }
        }
    }
    let mut feed = [None; 4];
    let mut root = expected.cut;
    for img in [left, right] {
        for key in 0..4u8 {
            if owned(expected.split as usize, img.owner, key) {
                root[key as usize] = img.root[key as usize];
            }
        }
        for i in 0..4 {
            if let Some(entry) = img.feed[i] {
                if feed[i].is_some() {
                    return Err(Refusal::Unbound);
                }
                feed[i] = Some(entry);
            }
        }
    }
    if feed != check.feed || root != check.root {
        return Err(Refusal::Unbound);
    }
    Ok(Applied {
        decisions: check.decisions,
        receipt_by_id: check.receipt_by_id,
        feed,
        root,
    })
}

fn effects_materialized(split: usize) -> [u8; 8] {
    [2, split as u8, 0, 0, 1, 1, 3, 3]
}

fn control_checks() -> Result<serde_json::Value> {
    let worlds = [
        World {
            early: [0; 4],
            current: [1, 2, 0, 1],
            order: [0, 1, 2, 3],
            fault: Fault::Clean,
        },
        World {
            early: [1, 2, 0, 1],
            current: [1, 2, 0, 1],
            order: [2, 0, 1, 3],
            fault: Fault::Reterm,
        },
        World {
            early: [0; 4],
            current: [0; 4],
            order: [3, 1, 0, 2],
            fault: Fault::LostLeft,
        },
        World {
            early: [0; 4],
            current: [2, 1, 0, 1],
            order: [1, 3, 0, 2],
            fault: Fault::LostRight,
        },
    ];
    let mut cases = 0u64;
    for task in FRESH {
        for split in 0..3 {
            let protocol = Protocol::compile(task, effects_materialized(split))?;
            for &base in &worlds {
                for order in orders() {
                    let world = World { order, ..base };
                    let ballot = protocol.propose(world).map_err(|_| {
                        GoalError::Invalid("effects control proposal failed".into())
                    })?;
                    let installed = protocol
                        .install(&ballot, world.anchor())
                        .map_err(|_| GoalError::Invalid("effects control failed".into()))?;
                    ensure(
                        installed == oracle::replay(task, world.current, world.order),
                        "D074 effects control differs from ordered oracle",
                    )?;
                    cases += 1;
                }
            }
        }
    }
    ensure(cases == 1728, "effects control schedule changed")?;
    Ok(json!({"control": "effects_materialized_replay", "cases": cases}))
}

pub(super) fn check() -> Result<serde_json::Value> {
    let pairs = state_pairs();
    let ord = orders();
    let default_order = ord[0];
    let mut cases = 0u64;
    let mut oracle_equal = 0u64;
    let mut collision_cases = 0u64;
    let mut boundary_rejected = 0u64;
    let mut altered = 0u64;
    let mut verdict_only = 0u64;
    let mut stale_cut = 0u64;
    let mut stale_parent = 0u64;
    let mut stale_epoch = 0u64;
    let mut order_rejected = 0u64;
    for task in FRESH {
        let collides = {
            let mut writes = [false; 4];
            let mut duplicate = false;
            for action in task.actions {
                if let Some(key) = action.write {
                    if writes[key as usize] {
                        duplicate = true;
                    }
                    writes[key as usize] = true;
                }
            }
            duplicate
        };
        for split in 0..3 {
            let protocol = Protocol::compile(task, effects_materialized(split))?;
            for &(early, current) in &pairs {
                for &order in &ord {
                    let world = World {
                        early,
                        current,
                        order,
                        fault: Fault::Clean,
                    };
                    let anchor = world.anchor();
                    let proposed = protocol.propose(world).map_err(refused)?;
                    let (decisions, owners) = proposed
                        .effects()
                        .ok_or_else(|| refused(Refusal::Invalid))?;
                    let expected = identity(task, split, anchor, order, decisions, false);
                    let first = prepare(expected, 0, owners[0])?;
                    let second = prepare(expected, 1, owners[1])?;
                    let installed =
                        install(expected, Some(first), Some(second)).map_err(refused)?;
                    ensure(
                        installed == oracle::replay(task, current, order),
                        "checked images differ from ordered oracle",
                    )?;
                    cases += 1;
                    oracle_equal += 1;
                    if collides {
                        collision_cases += 1;
                    }
                }
            }
            let focus = World {
                early: [0; 4],
                current: [0; 4],
                order: default_order,
                fault: Fault::Clean,
            };
            let anchor = focus.anchor();
            let truth = oracle::replay(task, focus.current, default_order);
            let expected = identity(task, split, anchor, default_order, truth.decisions, false);
            let first = image(task, split, anchor, default_order, truth, 0);
            let second = image(task, split, anchor, default_order, truth, 1);
            boundary_rejected += boundary::check(expected, first, second)?;
            let (count, only) =
                boundary::mutations(task, split, default_order, truth, expected, first, second)?;
            altered += count;
            verdict_only += only;
            for &(early, current) in &pairs {
                let world = World {
                    early,
                    current,
                    order: default_order,
                    fault: Fault::Clean,
                };
                let anchor = world.anchor();
                let truth = oracle::replay(task, current, default_order);
                let expected = identity(task, split, anchor, default_order, truth.decisions, false);
                if early != current {
                    let mut old = anchor;
                    old.parent = old.parent.saturating_sub(1).max(1);
                    old.cut = early;
                    let old_truth = oracle::replay(task, early, default_order);
                    ensure(
                        install(
                            expected,
                            Some(image(task, split, old, default_order, old_truth, 0)),
                            Some(image(task, split, old, default_order, old_truth, 1)),
                        )
                        .is_err(),
                        "stale cut image accepted",
                    )?;
                    stale_cut += 1;
                }
                let mut wrong = anchor;
                wrong.parent += 1;
                ensure(
                    install(
                        expected,
                        Some(image(task, split, wrong, default_order, truth, 0)),
                        Some(image(task, split, wrong, default_order, truth, 1)),
                    )
                    .is_err(),
                    "stale parent image accepted",
                )?;
                stale_parent += 1;
                let mut wrong = anchor;
                wrong.epoch += 1;
                ensure(
                    install(
                        expected,
                        Some(image(task, split, wrong, default_order, truth, 0)),
                        Some(image(task, split, wrong, default_order, truth, 1)),
                    )
                    .is_err(),
                    "stale epoch image accepted",
                )?;
                stale_epoch += 1;
            }
            for &from in &ord {
                let world = World {
                    early: [0; 4],
                    current: [1, 2, 0, 1],
                    order: from,
                    fault: Fault::Clean,
                };
                let anchor = world.anchor();
                let truth = oracle::replay(task, world.current, from);
                let first = image(task, split, anchor, from, truth, 0);
                let second = image(task, split, anchor, from, truth, 1);
                for &to in &ord {
                    if to == from {
                        continue;
                    }
                    let wrong = identity(task, split, anchor, to, truth.decisions, false);
                    ensure(
                        install(wrong, Some(first), Some(second)).is_err(),
                        "order identity image accepted",
                    )?;
                    order_rejected += 1;
                }
            }
        }
    }
    ensure(
        cases == 6 * 3 * 1296 * 24
            && oracle_equal == cases
            && collision_cases == 1296 * 3 * 24
            && boundary_rejected > 0
            && stale_cut == 6 * 3 * 1215
            && stale_parent == 6 * 3 * 1296
            && stale_epoch == 6 * 3 * 1296
            && order_rejected == 6 * 3 * 23 * 24
            && altered > 0
            && verdict_only > 0,
        "checked image schedule changed",
    )?;
    let control = control_checks()?;
    Ok(json!({
        "tasks": 6,
        "splits": 3,
        "states": pairs.len(),
        "orders": ord.len(),
        "cases": cases,
        "oracle_equal": oracle_equal,
        "collision_cases": collision_cases,
        "boundary_rejected": boundary_rejected,
        "stale_cut_rejected": stale_cut,
        "stale_parent_rejected": stale_parent,
        "stale_epoch_rejected": stale_epoch,
        "order_identity_rejected": order_rejected,
        "altered_rejected": altered,
        "verdict_only_rejected": verdict_only,
        "control": control
    }))
}
