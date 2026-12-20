//! Independent bounded semantics for the public tournament protocol API.

#[path = "tournament_semantics/fixtures.rs"]
mod fixtures;
#[path = "tournament_semantics/model.rs"]
mod model;

use fixtures::{
    ARITY, FAULTS, Four, all_orders, all_states, all_tasks, code, compact_pairs, focused_pairs,
    state_pairs,
};
use model::{Plan, World, canonical_plan, check, compile, expected, replay, valid_task};
use qoredb_goals::tournament::{Action, CONTROLS, Fault, Protocol, Refusal, TASKS, Task};

fn world(early: Four, current: Four, order: Four, fault: Fault) -> World {
    World {
        early,
        current,
        order,
        fault,
    }
}

fn all_fault_refusals(protocol: &Protocol, early: Four, current: Four, order: Four) {
    for (fault, refusal) in [
        (Fault::Revoked, Refusal::Revoked),
        (Fault::MissingInput, Refusal::MissingInput),
    ] {
        assert_eq!(protocol.decide(early, current, order, fault), Err(refusal));
    }
}

fn stale_trust_active(plan: &Plan, side: usize, fault: Fault, changed: bool) -> bool {
    let lost = matches!((fault, side), (Fault::LostLeft, 0) | (Fault::LostRight, 1));
    matches!(plan.sources[side], 2 | 3) && changed && !lost && plan.gaps[side] == 1
}

#[test]
fn exhaustive_bounded_history_semantics_and_faults() {
    let orders = all_orders();
    assert_eq!(orders.len(), 24);
    let pairs = state_pairs();
    assert_eq!(pairs.len(), 1296);
    assert!(pairs.iter().any(|(e, c)| {
        e.iter().zip(c).any(|(a, b)| *a == 2 && *b == 1)
            && e.iter().zip(c).any(|(a, b)| *a == 0 && *b == 1)
    }));
    let cases = [
        (TASKS[2], CONTROLS[3]),
        (TASKS[2], code([0, 0, 0, 1], [2, 0], [1, 0])),
        (
            fixtures::custom_tasks()[1],
            code([0, 1, 1, 0], [4, 4], [0, 0]),
        ),
    ];
    let mut count = 0usize;
    for (task, c) in cases {
        let (protocol, plan) = compile(task, c);
        for (early, current) in &pairs {
            for order in &orders {
                for fault in FAULTS {
                    let _ = check(
                        task,
                        &protocol,
                        &plan,
                        c,
                        world(*early, *current, *order, fault),
                    );
                    count += 1;
                }
            }
        }
    }
    println!("exhaustive_bounded_history_semantics cases={count}");
}

#[test]
fn controlled_families_and_off_menu_tasks() {
    let orders = all_orders();
    let pairs = focused_pairs();
    let tasks = all_tasks();
    let mut count = 0usize;
    let mut read_only = 0usize;
    for c in CONTROLS {
        for task in &tasks {
            let (protocol, plan) = compile(*task, c);
            for (early, current) in &pairs {
                for order in &orders {
                    for fault in FAULTS {
                        let got = check(
                            *task,
                            &protocol,
                            &plan,
                            c,
                            world(*early, *current, *order, fault),
                        );
                        if matches!(got, Ok(d) if d.contains(&3)) {
                            read_only += 1;
                        }
                        all_fault_refusals(&protocol, *early, *current, *order);
                        count += 3;
                    }
                }
            }
        }
    }
    assert!(read_only > 0);
    println!(
        "controlled_families_and_off_menu_tasks cases={count} read_only={read_only} pairs={} tasks={}",
        pairs.len(),
        tasks.len()
    );
}

#[test]
fn mixed_sources_repairs_and_noncanonical_codes() {
    let orders = all_orders();
    let pairs = compact_pairs();
    let mut codes = vec![];
    for s in 0u8..5 {
        for g in 0u8..5 {
            codes.push(code(
                [s % 3, s % 3, g % 2, (s + g) % 2],
                [s, (s + 2) % 5],
                [g, (g + 1) % 5],
            ));
        }
    }
    codes.extend([
        code([2, 2, 1, 1], [0, 0], [4, 4]),
        code([0, 2, 0, 1], [0, 0], [0, 0]),
        code([1, 1, 0, 0], [0, 0], [3, 3]),
        code([2, 1, 1, 1], [3, 4], [1, 2]),
    ]);
    let tasks = [
        TASKS[2],
        fixtures::custom_tasks()[0],
        fixtures::custom_tasks()[1],
    ];
    let mut count = 0usize;
    for c in &codes {
        for task in tasks {
            let (protocol, plan) = compile(task, *c);
            for (early, current) in &pairs {
                for order in &orders {
                    for fault in FAULTS {
                        let _ = check(
                            task,
                            &protocol,
                            &plan,
                            *c,
                            world(*early, *current, *order, fault),
                        );
                        count += 1;
                    }
                }
            }
        }
    }
    println!(
        "mixed_sources_repairs_and_noncanonical_codes codes={} pairs={} cases={count}",
        codes.len(),
        pairs.len()
    );
}

#[test]
fn loss_without_repair_and_local_verdict_ambiguity() {
    let orders = all_orders();
    let mut blocked = 0usize;
    let mut repaired = 0usize;
    for source in 1u8..5 {
        for gap in 0u8..5 {
            let c = code([0, 1, 0, 1], [source, source], [gap, gap]);
            let (protocol, plan) = compile(TASKS[2], c);
            for order in &orders {
                for lost in [Fault::LostLeft, Fault::LostRight] {
                    let got = check(
                        TASKS[2],
                        &protocol,
                        &plan,
                        c,
                        world([0; 4], [1, 2, 0, 1], *order, lost),
                    );
                    if matches!(gap, 0..=2) {
                        assert_eq!(got, Err(Refusal::Unavailable));
                        blocked += 1;
                    } else {
                        assert_ne!(got, Err(Refusal::Unavailable));
                        repaired += 1;
                    }
                }
            }
        }
    }
    assert!(blocked > 0 && repaired > 0);

    let mut ambiguous = 0usize;
    let mut witness = None;
    for split in 0u8..3 {
        for task in all_tasks() {
            let c = code([0, split, 0, 1], [4, 4], [0, 0]);
            let (protocol, plan) = compile(task, c);
            for current in all_states() {
                for order in &orders {
                    if matches!(
                        check(
                            task,
                            &protocol,
                            &plan,
                            c,
                            world(current, current, *order, Fault::Clean)
                        ),
                        Err(Refusal::Ambiguous)
                    ) {
                        ambiguous += 1;
                        witness.get_or_insert((task.name, split, current, *order));
                    }
                }
            }
        }
    }
    assert!(
        ambiguous > 0,
        "expected ambiguous local verdict resolutions"
    );
    println!(
        "loss_without_repair blocked={blocked} repaired={repaired}; ambiguous={ambiguous} witness={witness:?}"
    );
}

#[test]
fn stale_trust_counterexamples_and_not_every_proposal_is_safe() {
    let orders = all_orders();
    let tasks = all_tasks();
    let mut stale_ack = 0usize;
    let mut changed_decision = 0usize;
    let mut safe_codes = 0usize;
    let mut unsafe_codes = 0usize;
    let mut sample_codes = CONTROLS.to_vec();
    for source in [2u8, 3] {
        for split in 0u8..3 {
            sample_codes.push(code([0, split, 0, 1], [source, 0], [1, 0]));
            sample_codes.push(code([1, split, 1, 0], [source, 3], [1, 3]));
        }
    }
    sample_codes.push(code([0, 1, 0, 1], [2, 2], [0, 0]));
    sample_codes.push(code([0, 1, 0, 1], [3, 3], [0, 0]));
    for c in sample_codes {
        let plan = canonical_plan(c).expect("code");
        let mut code_safe = true;
        for task in &tasks {
            let (protocol, _) = compile(*task, c);
            for (early, current) in compact_pairs() {
                for order in &orders {
                    for fault in FAULTS {
                        let got = check(
                            *task,
                            &protocol,
                            &plan,
                            c,
                            world(early, current, *order, fault),
                        );
                        let fresh = replay(*task, current, *order);
                        let changed = early != current || fault == Fault::Reterm;
                        let active = [0, 1]
                            .into_iter()
                            .any(|side| stale_trust_active(&plan, side, fault, changed));
                        match got {
                            Ok(d) if d == fresh => {
                                if active {
                                    stale_ack += 1;
                                    code_safe = false;
                                }
                            }
                            Ok(_) => {
                                if active {
                                    changed_decision += 1;
                                }
                                code_safe = false;
                            }
                            Err(_) => code_safe = false,
                        }
                    }
                }
            }
        }
        if code_safe {
            safe_codes += 1;
        } else {
            unsafe_codes += 1;
        }
    }
    assert!(
        changed_decision > 0,
        "stale trust must change some decision"
    );
    assert!(
        stale_ack > 0,
        "stale trust can be accepted without a visible difference"
    );
    assert!(
        safe_codes >= CONTROLS.len(),
        "controls should be safe in this bounded model"
    );
    assert!(unsafe_codes > 0, "not every proposal is safe");
    println!(
        "stale changed_decision={changed_decision} stale_ack={stale_ack} safe_codes={safe_codes} unsafe_codes={unsafe_codes}"
    );
}

#[test]
fn invalid_codes_tasks_and_states_are_refused() {
    let base = CONTROLS[0];
    for i in 0..8 {
        for bad in [ARITY[i], ARITY[i].saturating_add(1), 255] {
            let mut c = base;
            c[i] = bad;
            assert!(Protocol::compile(TASKS[0], c).is_err(), "token {i}={bad}");
        }
    }
    let bad_tasks = [
        Task {
            name: "latest",
            actions: [Action {
                latest: 16,
                effective: 0,
                write: Some(0),
                insert: true,
            }; 4],
        },
        Task {
            name: "effective",
            actions: [Action {
                latest: 0,
                effective: 16,
                write: Some(0),
                insert: true,
            }; 4],
        },
        Task {
            name: "key",
            actions: [Action {
                latest: 0,
                effective: 0,
                write: Some(4),
                insert: true,
            }; 4],
        },
        Task {
            name: "read_insert",
            actions: [Action {
                latest: 0,
                effective: 0,
                write: None,
                insert: true,
            }; 4],
        },
    ];
    for task in bad_tasks {
        assert!(!valid_task(task));
        assert!(Protocol::compile(task, base).is_err());
    }
    let edge = Task {
        name: "edge",
        actions: [Action {
            latest: 15,
            effective: 15,
            write: Some(3),
            insert: true,
        }; 4],
    };
    assert!(valid_task(edge));
    assert!(Protocol::compile(edge, base).is_ok());
    for task in fixtures::custom_tasks() {
        assert!(valid_task(task));
        for split in 0..3 {
            for seal in 0..3 {
                assert!(Protocol::compile(task, code([seal, split, 0, 0], [2, 1], [1, 2])).is_ok());
            }
        }
    }

    let (protocol, plan) = compile(TASKS[2], base);
    let good: Four = [0, 1, 2, 3];
    let invalid_orders = [
        [0, 0, 1, 2],
        [0, 1, 2, 2],
        [0, 1, 2, 4],
        [0, 1, 3, 3],
        [1, 1, 2, 3],
    ];
    for order in invalid_orders {
        for fault in [Fault::Clean, Fault::Revoked, Fault::MissingInput] {
            assert_eq!(
                check(
                    TASKS[2],
                    &protocol,
                    &plan,
                    base,
                    world([0; 4], [0; 4], order, fault)
                ),
                Err(Refusal::Invalid)
            );
        }
    }
    for i in 0..4 {
        let mut early = [0; 4];
        early[i] = 3;
        assert_eq!(
            protocol.decide(early, [0; 4], good, Fault::Clean),
            Err(Refusal::Invalid)
        );
        let mut current = [0; 4];
        current[i] = 3;
        assert_eq!(
            protocol.decide([0; 4], current, good, Fault::Clean),
            Err(Refusal::Invalid)
        );
        for (e, c) in [(1, 0), (1, 2), (2, 0)] {
            let mut early = [0; 4];
            let mut current = [0; 4];
            early[i] = e;
            current[i] = c;
            assert_eq!(
                protocol.decide(early, current, good, Fault::Revoked),
                Err(Refusal::Invalid)
            );
        }
    }
    for (e, c) in [(0, 1), (0, 2), (2, 1)] {
        let early = [e, e, e, e];
        let current = [c, c, c, c];
        for fault in FAULTS {
            let _ = check(
                TASKS[2],
                &protocol,
                &plan,
                base,
                world(early, current, good, fault),
            );
        }
    }
    for fault in [Fault::Revoked, Fault::MissingInput] {
        for order in all_orders() {
            assert_eq!(
                protocol.decide([0; 4], [0; 4], order, fault),
                Err(if fault == Fault::Revoked {
                    Refusal::Revoked
                } else {
                    Refusal::MissingInput
                })
            );
        }
    }
    let _ = expected(TASKS[2], &plan, world([0; 4], [0; 4], good, Fault::Clean));
}
