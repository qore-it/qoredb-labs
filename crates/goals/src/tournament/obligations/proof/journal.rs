use super::*;
use crate::tournament::{
    Fault, Protocol, Refusal, Task,
    machine::{Fact, Kernel},
    oracle,
    protocol::{Applied, Request, World},
};
use serde_json::json;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Journal {
    voter: u8,
    parent: u64,
    epoch: u64,
    base: Four,
    writes: [Option<u8>; 4],
}

impl Journal {
    fn from_world(w: World, voter: u8) -> Self {
        let anchor = w.anchor();
        Self {
            voter,
            parent: anchor.parent,
            epoch: anchor.epoch,
            base: w.early,
            writes: std::array::from_fn(|i| (w.early[i] != w.current[i]).then_some(w.current[i])),
        }
    }

    fn fingerprint(&self) -> u64 {
        let mut h = mix(DIGEST_SEED, &[self.voter]);
        h = mix(h, &self.parent.to_be_bytes());
        h = mix(h, &self.epoch.to_be_bytes());
        h = mix(h, &self.base);
        for change in self.writes {
            h = mix(h, &[change.map_or(0, |v| v + 1)]);
        }
        h
    }
}

#[derive(Clone, Copy, Debug)]
struct Verified {
    journal: Journal,
    fingerprint: u64,
}

fn verified(journal: Journal) -> Verified {
    Verified {
        journal,
        fingerprint: journal.fingerprint(),
    }
}

fn recover(journal: &Journal) -> (Four, u8) {
    let mut state = journal.base;
    let mut visits = 0;
    for (i, change) in journal.writes.iter().enumerate() {
        visits += 1;
        if let Some(value) = change {
            state[i] = *value;
        }
    }
    (state, visits)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Expect {
    voter: u8,
    pinned: Journal,
    split: usize,
    request: Request,
}

fn want(task: Task, split: usize, world: World, order: Four, voter: u8) -> Expect {
    Expect {
        voter,
        pinned: Journal::from_world(world, voter),
        split,
        request: Request {
            task,
            order,
            anchor: world.anchor(),
        },
    }
}

fn primary_reads(kernel: &Kernel, state: Four, paused: bool) -> Attempt<[u8; 2]> {
    if paused {
        return Err(Refusal::Unavailable);
    }
    Ok([kernel.key(state, 0), kernel.key(state, 1)])
}

fn accept_optional(
    kernel: &Kernel,
    evidence: Option<Verified>,
    expected: Expect,
    requested_order: Four,
) -> Attempt<Applied> {
    evidence.map_or(Err(Refusal::Unavailable), |evidence| {
        accept(kernel, evidence, expected, requested_order)
    })
}

fn accept(
    kernel: &Kernel,
    evidence: Verified,
    expected: Expect,
    requested_order: Four,
) -> Attempt<Applied> {
    if !valid_order(requested_order) {
        return Err(Refusal::Invalid);
    }
    if requested_order != expected.request.order
        || expected.request.task != kernel.task
        || expected.split != kernel.split
        || evidence.journal.fingerprint() != evidence.fingerprint
        || evidence.journal != expected.pinned
        || evidence.journal.voter != expected.voter
        || evidence.journal.parent != expected.request.anchor.parent
        || evidence.journal.epoch != expected.request.anchor.epoch
    {
        return Err(Refusal::Unbound);
    }
    let (cut, visits) = recover(&evidence.journal);
    if visits != 4 || cut != expected.request.anchor.cut {
        return Err(Refusal::Unbound);
    }
    let facts = [Fact::Raw(kernel.key(cut, 0)), Fact::Raw(kernel.key(cut, 1))];
    let decisions = kernel
        .run(facts, expected.request.order)
        .ok_or(Refusal::Ambiguous)?;
    apply(
        kernel.task,
        expected.request.anchor,
        expected.request.order,
        decisions,
    )
}

fn outcome_replay(split: usize) -> [u8; 8] {
    [0, split as u8, 0, 1, 2, 2, 3, 3]
}

fn protocol_checks() -> Result<serde_json::Value> {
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
    let mut anchor_rejected = 0u64;
    let mut invalid_rejected = 0u64;
    for task in FRESH {
        for split in 0..3 {
            let protocol = Protocol::compile(task, outcome_replay(split))?;
            for &base in &worlds {
                for order in orders() {
                    let world = World { order, ..base };
                    let ballot = protocol
                        .propose(world)
                        .map_err(|_| GoalError::Invalid("replay control proposal failed".into()))?;
                    let installed = protocol
                        .install(&ballot, world.anchor())
                        .map_err(|_| GoalError::Invalid("replay control failed".into()))?;
                    ensure(
                        installed == oracle::replay(task, world.current, world.order),
                        "D074 replay control differs from ordered oracle",
                    )?;
                    cases += 1;
                    let mut wrong = world.anchor();
                    wrong.parent += 1;
                    ensure(
                        protocol.install(&ballot, wrong) == Err(Refusal::Unbound),
                        "wrong parent accepted",
                    )?;
                    let mut wrong = world.anchor();
                    wrong.epoch += 1;
                    ensure(
                        protocol.install(&ballot, wrong) == Err(Refusal::Unbound),
                        "wrong epoch accepted",
                    )?;
                    let mut wrong = world.anchor();
                    wrong.cut[0] = if wrong.cut[0] == 2 {
                        0
                    } else {
                        wrong.cut[0] + 1
                    };
                    ensure(
                        protocol.install(&ballot, wrong) == Err(Refusal::Unbound),
                        "changed cut accepted",
                    )?;
                    anchor_rejected += 3;
                }
            }
            for bad in [
                [0, 0, 1, 2],
                [0, 1, 2, 4],
                [0, 1, 3, 3],
                [1, 1, 2, 3],
                [0, 2, 1, 1],
            ] {
                let world = World {
                    early: [0; 4],
                    current: [0; 4],
                    order: bad,
                    fault: Fault::Clean,
                };
                ensure(
                    protocol.propose(world) == Err(Refusal::Invalid),
                    "invalid order was proposed",
                )?;
                invalid_rejected += 1;
            }
        }
    }
    ensure(
        cases == 1728 && anchor_rejected == 5184 && invalid_rejected == 90,
        "protocol schedule changed",
    )?;
    Ok(json!({
        "control": "outcome_input_replay",
        "cases": cases,
        "anchor_rejected": anchor_rejected,
        "invalid_order_rejected": invalid_rejected
    }))
}

pub(super) fn check() -> Result<serde_json::Value> {
    let pairs = state_pairs();
    let ord = orders();
    let default_order = [0, 1, 2, 3];
    let mut one_pass = 0u64;
    let mut halves = 0u64;
    let mut cut_keys = 0u64;
    let mut changed_keys = 0u64;
    let mut parent_changed_cases = 0u64;
    let mut clean_fallback = 0u64;
    let mut paused_primary_absent = 0u64;
    let mut ordered_cases = 0u64;
    let mut paused_cases = 0u64;
    let mut missing_rejected = 0u64;
    let mut corrupt_rejected = 0u64;
    let mut corrupt_digest = 0u64;
    let mut corrupt_clean = 0u64;
    let mut other_voter_rejected = 0u64;
    let mut epoch_rejected = 0u64;
    let mut parent_rejected = 0u64;
    let mut order_rejected = 0u64;
    for task in FRESH {
        for split in 0..3 {
            let kernel = Kernel::compile(task, split)?;
            for &(early, current) in &pairs {
                let base_world = World {
                    early,
                    current,
                    order: default_order,
                    fault: Fault::Clean,
                };
                let journal = Journal::from_world(base_world, 0);
                let evidence = verified(journal);
                let (cut, visits) = recover(&journal);
                ensure(
                    visits == 4 && cut == current,
                    "journal did not reconstruct the exact cut",
                )?;
                one_pass += 1;
                let independent = primary_reads(&kernel, current, false).map_err(refused)?;
                let reconstructed = [kernel.key(cut, 0), kernel.key(cut, 1)];
                ensure(
                    independent == reconstructed,
                    "journal halves differ from independent reads",
                )?;
                halves += 2;
                cut_keys += 4;
                let changed = (0..4).filter(|&i| early[i] != current[i]).count();
                changed_keys += changed as u64;
                if changed == 0 {
                    clean_fallback += 1;
                } else {
                    parent_changed_cases += 1;
                }
                ensure(
                    primary_reads(&kernel, current, true) == Err(Refusal::Unavailable),
                    "paused state had a primary",
                )?;
                paused_primary_absent += 1;
                let expected = want(task, split, base_world, default_order, 0);
                ensure(
                    accept_optional(&kernel, None, expected, default_order)
                        == Err(Refusal::Unavailable),
                    "missing journal was accepted",
                )?;
                missing_rejected += 1;
                for i in 0..4 {
                    if let Some(value) = journal.writes[i] {
                        let wrong = (value + 1) % 3;
                        let mut bad = journal;
                        bad.writes[i] = Some(wrong);
                        let stale = Verified {
                            journal: bad,
                            fingerprint: journal.fingerprint(),
                        };
                        let expected = want(task, split, base_world, default_order, 0);
                        ensure(
                            accept(&kernel, stale, expected, default_order).is_err(),
                            "corrupt journal digest accepted",
                        )?;
                        corrupt_digest += 1;
                        ensure(
                            accept(&kernel, verified(bad), expected, default_order).is_err(),
                            "corrupt journal cut accepted",
                        )?;
                        let mut superseded = journal;
                        superseded.base[i] = (journal.base[i] + 1) % 3;
                        ensure(
                            recover(&superseded).0 == current
                                && accept(&kernel, verified(superseded), expected, default_order)
                                    .is_err(),
                            "substituted predecessor with the same tip",
                        )?;
                        corrupt_rejected += 1;
                    } else {
                        let mut bad = journal;
                        let old = bad.base[i];
                        bad.base[i] = if old == 0 { 1 } else { 0 };
                        let expected = want(task, split, base_world, default_order, 0);
                        ensure(
                            accept(&kernel, verified(bad), expected, default_order).is_err(),
                            "corrupt clean base accepted",
                        )?;
                        corrupt_clean += 1;
                        corrupt_rejected += 1;
                    }
                }
                let mut other = journal;
                other.voter = 1;
                let expected = want(task, split, base_world, default_order, 0);
                ensure(
                    accept(&kernel, verified(other), expected, default_order).is_err(),
                    "another voter's journal was accepted",
                )?;
                other_voter_rejected += 1;
                let expected = want(task, split, base_world, default_order, 1);
                ensure(
                    accept(&kernel, evidence, expected, default_order).is_err(),
                    "missing voter's journal was accepted",
                )?;
                other_voter_rejected += 1;
                let mut epoch = journal;
                epoch.epoch += 1;
                let expected = want(task, split, base_world, default_order, 0);
                ensure(
                    accept(&kernel, verified(epoch), expected, default_order).is_err(),
                    "epoch mismatch accepted",
                )?;
                epoch_rejected += 1;
                let mut parent = journal;
                parent.parent += 1;
                let expected = want(task, split, base_world, default_order, 0);
                ensure(
                    accept(&kernel, verified(parent), expected, default_order).is_err(),
                    "parent mismatch accepted",
                )?;
                parent_rejected += 1;
                for &order in &ord {
                    let world = World {
                        order,
                        ..base_world
                    };
                    let expected = want(task, split, world, order, 0);
                    let installed = accept(&kernel, evidence, expected, order).map_err(refused)?;
                    ensure(
                        installed == oracle::replay(task, current, order),
                        "journal reconstruction differs from ordered oracle",
                    )?;
                    ordered_cases += 1;
                    paused_cases += 1;
                    let changed_order = [order[1], order[0], order[2], order[3]];
                    ensure(
                        accept(&kernel, evidence, expected, changed_order) == Err(Refusal::Unbound),
                        "changed order identity accepted",
                    )?;
                    order_rejected += 1;
                }
            }
        }
    }
    let expected_ordered = 6 * 3 * 1296 * 24;
    ensure(
        one_pass == 6 * 3 * 1296
            && halves == 2 * 6 * 3 * 1296
            && cut_keys == 4 * 6 * 3 * 1296
            && ordered_cases == expected_ordered
            && paused_cases == expected_ordered
            && paused_primary_absent == 6 * 3 * 1296
            && parent_changed_cases == 6 * 3 * 1215
            && clean_fallback == 6 * 3 * 81
            && missing_rejected == 6 * 3 * 1296
            && other_voter_rejected == 2 * 6 * 3 * 1296
            && epoch_rejected == 6 * 3 * 1296
            && parent_rejected == 6 * 3 * 1296
            && order_rejected == expected_ordered
            && changed_keys > 0
            && corrupt_rejected > 0
            && corrupt_clean > 0
            && corrupt_digest > 0,
        "predecessor journal schedule changed",
    )?;
    let protocol = protocol_checks()?;
    Ok(json!({
        "tasks": 6,
        "splits": 3,
        "states": pairs.len(),
        "orders": ord.len(),
        "one_pass_cuts": one_pass,
        "independent_half_reads": halves,
        "cut_key_checks": cut_keys,
        "changed_keys": changed_keys,
        "same_tip_rejected":changed_keys,
        "ordered_cases": ordered_cases,
        "parent_changed_cases": parent_changed_cases,
        "clean_fallback_cases": clean_fallback,
        "paused_no_primary_cases": paused_cases,
        "paused_primary_absent_rejected": paused_primary_absent,
        "missing_journal_rejected": missing_rejected,
        "corrupt_rejected": corrupt_rejected,
        "corrupt_digest_rejected": corrupt_digest,
        "corrupt_clean_rejected": corrupt_clean,
        "other_voter_rejected": other_voter_rejected,
        "epoch_mismatch_rejected": epoch_rejected,
        "parent_mismatch_rejected": parent_rejected,
        "order_identity_rejected": order_rejected,
        "protocol": protocol
    }))
}
