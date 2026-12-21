use super::{
    arena::Arena,
    evaluation::Suite,
    grammar::canonical,
    propose::{self, Method, Run, SEEDS},
    *,
};
use crate::{canonical::digest_of, convergence::causal::portfolio::Book};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn structure(c: Code) -> [u8; 6] {
    // Don't reward layouts, partition labels or simply exchanging the two actors.
    let mut roles = [[c[4], c[6]], [c[5], c[7]]];
    roles.sort_unstable();
    let [[l, a], [r, b]] = roles;
    [c[0], c[3], l, a, r, b]
}

fn new_structure(c: Code) -> bool {
    !CONTROLS
        .iter()
        .any(|&other| structure(other) == structure(c))
}

fn headroom(arena: &mut Arena, runs: &[Run]) -> Result<Vec<Code>> {
    let known = runs
        .iter()
        .flat_map(|r| r.training.iter().map(|(c, _)| structure(*c)))
        .collect::<BTreeSet<_>>();
    let mut witnesses = vec![];
    let mut extra = BTreeSet::new();
    // Existence witnesses, never supplied to any generator.
    for source in [2, 3] {
        for peer in [0, 2, 3] {
            for repair in [3, 4] {
                let code = canonical([0, 0, 0, 1, source, peer, repair, 4])?;
                let key = structure(code);
                if new_structure(code)
                    && !known.contains(&key)
                    && !extra.contains(&key)
                    && arena.feedback(code)?.fit
                {
                    extra.insert(key);
                    witnesses.push(code);
                }
            }
        }
    }
    Ok(witnesses)
}

fn summary(arena: &Arena, run: &Run) -> Value {
    let mut good = vec![];
    let mut exact = 0;
    let mut survived = BTreeSet::new();
    let mut structural = BTreeSet::new();
    for &c in &run.frozen {
        let candidate = &arena.proposals[&c];
        let ok =
            candidate.development.safe() && candidate.challenge.as_ref().is_some_and(|a| a.safe());
        exact += usize::from(ok);
        if ok && arena.prices[&candidate.cost].fits > 0 {
            good.push(c);
            survived.insert(structure(c));
            if new_structure(c) {
                structural.insert(structure(c));
            }
        }
    }
    json!({"method":run.method,"seed":run.seed,"exact":exact,"priced":good.len(),
        "distinct":survived.len(),"new_structures":structural.len(),"survivors":good,
        "work":run.work,"drafts":run.drafts,"training_calls":run.training.len(),
        "frozen_calls":run.frozen.len()})
}

fn assess(arena: &Arena, code: Code) -> Value {
    let p = &arena.proposals[&code];
    let quote = &arena.prices[&p.cost];
    let safe = p.development.safe() && p.challenge.as_ref().is_some_and(|s| s.safe());
    json!({"code":code,"safe":safe,"fits":quote.fits,"margin_ns":quote.best_margin_ns,
        "owner_rounds":p.cost.rounds,"conditional":safe && quote.fits>0})
}

fn standings(arena: &Arena, runs: &[Run]) -> Result<Value> {
    let mut pool = BTreeSet::new();
    let mut eligible = BTreeSet::new();
    let mut scored = vec![];
    for method in [
        Method::Enumeration,
        Method::Constructive,
        Method::Evolution,
        Method::Neural,
    ] {
        let mut codes = BTreeSet::new();
        let mut discovered = BTreeSet::new();
        let mut work = 0;
        let mut seeds = 0;
        for run in runs.iter().filter(|r| r.method == method) {
            seeds += 1;
            work += run.work;
            for &c in &run.frozen {
                pool.insert(c);
                let p = &arena.proposals[&c];
                if p.development.safe()
                    && p.challenge.as_ref().is_some_and(|s| s.safe())
                    && arena.prices[&p.cost].fits > 0
                {
                    eligible.insert(c);
                    codes.insert(c);
                    if new_structure(c) {
                        discovered.insert(structure(c));
                    }
                }
            }
        }
        if seeds > 0 {
            ensure(seeds == SEEDS.len(), "missing proposal seed")?;
            scored.push(json!({"method":method,"seeds":seeds,"proposal_work":work,
                "funded_codes":codes.len(),"new_structures":discovered.len(),
                "structures":discovered}));
        }
    }
    let mut controls = vec![];
    let mut control_margin = i64::MIN;
    for c in CONTROLS {
        let assessment = assess(arena, c);
        if assessment["conditional"] == true {
            control_margin =
                control_margin.max(arena.prices[&arena.proposals[&c].cost].best_margin_ns);
        }
        controls.push(assessment);
    }
    let mut best = None;
    let mut stronger = vec![];
    let mut distinct = BTreeSet::new();
    for &c in &eligible {
        if !new_structure(c) {
            continue;
        }
        distinct.insert(structure(c));
        let margin = arena.prices[&arena.proposals[&c].cost].best_margin_ns;
        if best.is_none_or(|(h, _)| margin > h) {
            best = Some((margin, c));
        }
        if margin > control_margin {
            stronger.push(c);
        }
    }
    Ok(
        json!({"controls":controls,"methods":scored,"frozen_programs":pool.len(),
        "conditionally_funded":eligible.len(),"new_structures":distinct.len(),
        "best_new":best.map(|(_,c)|assess(arena,c)),"stronger_than_best_control":stronger,
        "training_only_or_unpriced_not_counted":true,"implementation_admitted":false}),
    )
}

fn graph(task: Task) -> Result<[Action; 4]> {
    ensure(
        task.actions
            .iter()
            .all(|a| a.latest < 16 && a.effective < 16 && a.write.map_or(!a.insert, |k| k < 4)),
        "invalid task footprint",
    )?;
    // All orders and all balanced key splits are public, so relabeling cannot create a holdout.
    crate::synthesis::certification::orders()
        .into_iter()
        .map(|perm| {
            let remap = |bits: u8| {
                perm.iter()
                    .enumerate()
                    .fold(0, |mask, (i, new)| mask | (((bits >> i) & 1) << new))
            };
            let mut normal = task.actions.map(|a| Action {
                latest: remap(a.latest),
                effective: remap(a.effective),
                write: a.write.map(|k| perm[k as usize]),
                insert: a.insert,
            });
            normal.sort_unstable();
            normal
        })
        .min()
        .ok_or_else(|| GoalError::Invalid("empty permutation set".into()))
}

pub(super) fn partition(development: &[Task], challenge: &[Task]) -> Result<()> {
    ensure(
        (1..=8).contains(&development.len()) && (1..=8).contains(&challenge.len()),
        "invalid task count",
    )?;
    let mut names = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for t in development.iter().chain(challenge) {
        ensure(
            !t.name.is_empty()
                && t.name.len() <= 64
                && names.insert(t.name)
                && seen.insert(graph(*t)?),
            "repeated task or exposed challenge graph",
        )?;
    }
    Ok(())
}

pub(super) fn execute(book: Book, development: &[Task], unseen: &[Task]) -> Result<Value> {
    partition(development, unseen)?;
    let mut arena = Arena::new(book, development)?;
    let mut runs = vec![];
    for code in CONTROLS {
        arena.feedback(code)?;
    }
    for seed in SEEDS {
        runs.push(propose::generate(Method::Enumeration, seed, |c| {
            arena.feedback(c)
        })?);
    }
    let gap = headroom(&mut arena, &runs)?;
    for method in [Method::Constructive, Method::Evolution, Method::Neural] {
        if method == Method::Neural && gap.is_empty() {
            continue;
        }
        for seed in SEEDS {
            runs.push(propose::generate(method, seed, |c| arena.feedback(c))?);
        }
    }
    // The challenge workload is constructed only after freezing every proposal.
    let freeze = digest_of(&runs)?;
    let challenge = Suite::new(unseen)?;
    let mut selected = BTreeSet::from(CONTROLS);
    selected.extend(runs.iter().flat_map(|r| r.frozen.iter().copied()));
    for c in selected {
        arena.feedback(c)?;
        arena.challenge(&challenge, c)?;
    }
    ensure(digest_of(&runs)? == freeze, "challenge changed proposals")?;
    let scores = runs.iter().map(|r| summary(&arena, r)).collect::<Vec<_>>();
    let templates = [arena.dev.templates(), challenge.templates()].concat();
    let raw = ARITY.iter().map(|&v| usize::from(v)).product::<usize>();
    let normalized = (0..raw)
        .map(|i| canonical(propose::unrank(i)))
        .collect::<Result<BTreeSet<_>>>()?;
    let structures = normalized
        .iter()
        .map(|&c| structure(c))
        .collect::<BTreeSet<_>>();
    let inventory = arena.inventory();
    Ok(
        json!({"grammar":{"arity":ARITY,"raw":raw,"canonical":normalized.len(),
        "structural":structures.len()},"templates":templates,"trained":!gap.is_empty(),
        "headroom_witnesses":gap,"frozen_sha256":freeze,"runs":runs,"scores":scores,
        "summary":standings(&arena,&runs)?,"inventory":inventory,
        "search_cost":{"per_seed_work_limit":propose::WORK_CAP,"feedback":propose::FEEDBACK,
            "frozen":propose::FROZEN,"unique_development_evaluations":arena.proposals.len(),
            "unique_challenge_evaluations":arena.proposals.values().filter(|p|p.challenge.is_some()).count(),
            "unique_quotes":arena.prices.len(),"unit":"bounded proposal work, not wall time or monetary cost"}}),
    )
}

#[test]
fn renaming_a_development_example_does_not_make_it_unseen() {
    let renamed = Task {
        name: "new",
        actions: [put(0, 0, 3, true); 4],
    };
    assert!(partition(&TASKS[..3], &[renamed]).is_err());
    let mut permuted = Task {
        name: "permuted",
        ..TASKS[2]
    };
    permuted.actions.rotate_left(1);
    assert!(partition(&TASKS[..3], &[permuted]).is_err());
    assert!(partition(&TASKS[..3], &TASKS[3..]).is_ok());
}

#[test]
fn generators_do_not_receive_frozen_feedback() {
    for method in [
        Method::Enumeration,
        Method::Constructive,
        Method::Evolution,
        Method::Neural,
    ] {
        let mut calls = vec![];
        let run = propose::generate(method, SEEDS[0], |code| {
            calls.push(code);
            Ok(arena::Feedback {
                broken: [true, false],
                ambiguous: false,
                reward: -85,
                fit: false,
            })
        })
        .unwrap();
        assert_eq!(calls.len(), 32);
        assert_eq!(run.frozen.len(), 16);
        assert!(run.frozen.iter().all(|c| !calls.contains(c)));
        assert_eq!(
            calls
                .into_iter()
                .chain(run.frozen)
                .collect::<BTreeSet<_>>()
                .len(),
            48
        );
        if method == Method::Neural {
            let m = run.learning.unwrap();
            assert_eq!(m["updates"], 32);
            assert_ne!(m["before"], m["after"]);
        }
    }
}
