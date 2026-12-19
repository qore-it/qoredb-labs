use super::{Result, acquisition, audit, check, plan::*, simulation::*};
use crate::frontier_space;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn names(mask: u8) -> Vec<&'static str> {
    LEVERS
        .into_iter()
        .enumerate()
        .filter_map(|(i, name)| (mask & (1 << i) != 0).then_some(name))
        .collect()
}

// Keep the whole truth table: changing a bottleneck can expose a different one.
pub(super) fn relief(model: &Model, actual: &Outcome) -> Result<u64> {
    let mut fits = u64::from(actual.failed == 0);
    for mask in 1..=ALL {
        if model.run(mask, false)?.failed == 0 {
            fits |= 1u64 << mask;
        }
    }
    Ok(fits)
}

pub(super) fn minimal(fits: u64) -> Vec<u8> {
    let mut out = vec![];
    for mask in 0..=ALL {
        if fits & (1u64 << mask) != 0 && !out.iter().any(|&other| mask & other == other) {
            out.push(mask);
        }
    }
    out
}

struct Cell {
    failures: u8,
    fits: u64,
    cost: [u128; 6],
    peak: u128,
    short: [u128; 2],
}

impl Cell {
    fn assess(m: Model) -> Result<Self> {
        let out = m.run(0, true)?;
        audit::verify(&m, &out)?;
        let fits = relief(&m, &out)?;
        let cost = [
            m.growing_space_bytes,
            m.memory_bytes,
            m.cost_pool_bytes,
            m.cost_link_bytes,
            m.ordered_ns_per_s,
            out.peak_queue_ms,
        ];
        check(
            cost.iter().all(|v| *v <= u64::MAX.into()),
            "convergence cost exceeds integer envelope",
        )?;
        Ok(Self {
            failures: out.failed,
            fits,
            cost,
            peak: out.peak_queue_ms,
            short: [out.urgent_shortfall, out.weekly_shortfall],
        })
    }
    fn survives(&self) -> bool {
        self.failures == 0
    }
}

struct Candidate {
    design: Design,
    id: String,
    cases: Vec<Cell>,
    joint: u64,
}

impl Candidate {
    fn evaluate(p: &Plan, base: &frontier_space::Plan, design: Design) -> Result<Self> {
        let mut cases = vec![];
        let mut joint = u64::MAX;
        for s in &p.scenarios {
            let cell = Cell::assess(Model::build(p, base, s, design)?)?;
            joint &= cell.fits;
            cases.push(cell);
        }
        Ok(Self {
            design,
            id: design.id(),
            cases,
            joint,
        })
    }
    fn receipt(&self) -> Value {
        let masks = self.cases.iter().map(|c| c.failures).collect::<Vec<_>>();
        let relief = self
            .cases
            .iter()
            .map(|c| minimal(c.fits))
            .collect::<Vec<_>>();
        let short = self.cases.iter().map(|c| c.short).collect::<Vec<_>>();
        let peaks = self.cases.iter().map(|c| c.peak).collect::<Vec<_>>();
        let costs = self.cases.iter().map(|c| c.cost).collect::<Vec<_>>();
        json!({"id":self.id,"design":self.design,"failures":masks,"minimal_ideal":relief,
            "joint_minimal_ideal":minimal(self.joint),"joint_model_fit":self.joint&1!=0,
            "shortfall_bytes":short,"peak_queue_ms":peaks,"cost":costs})
    }
}

fn dominates(a: &Candidate, b: &Candidate, scenarios: &[usize]) -> bool {
    let mut better = false;
    for &i in scenarios {
        let x = &a.cases[i];
        if !x.survives() {
            return false;
        }
        for (av, bv) in x.cost.iter().zip(b.cases[i].cost) {
            if *av > bv {
                return false;
            }
            better |= *av < bv;
        }
    }
    better
}

fn frontier<'a>(all: &'a [Candidate], scenarios: &[usize]) -> Vec<&'a str> {
    all.iter()
        .filter(|a| scenarios.iter().all(|&i| a.cases[i].survives()))
        .filter(|a| !all.iter().any(|b| dominates(b, a, scenarios)))
        .map(|a| a.id.as_str())
        .collect()
}

fn intervention_table(choices: impl Iterator<Item = u64>) -> Vec<Value> {
    let mut counts = [0usize; 64];
    for mask in choices {
        for (i, n) in counts.iter_mut().enumerate() {
            *n += usize::from(mask & (1 << i) != 0);
        }
    }
    counts
        .iter()
        .enumerate()
        .map(|(i, &n)| json!({"mask":i,"ideal":names(i as u8),"surviving":n}))
        .collect()
}

fn distribution(all: &[Candidate], i: usize) -> BTreeMap<&'static str, usize> {
    LEVERS
        .into_iter()
        .enumerate()
        .map(|(j, name)| {
            (
                name,
                all.iter()
                    .filter(|x| x.cases[i].failures & (1 << j) != 0)
                    .count(),
            )
        })
        .collect()
}

fn scenario(p: &Plan, all: &[Candidate], i: usize) -> Result<Value> {
    let inputs = all
        .iter()
        .map(|c| acquisition::Candidate {
            id: c.id.clone(),
            features: c.design.features(),
            survives: c.cases[i].survives(),
            blockers: c.cases[i].failures.into(),
        })
        .collect::<Vec<_>>();
    let s = &p.scenarios[i];
    let survivors = all.iter().filter(|c| c.cases[i].survives()).count();
    let mut by_authority = BTreeMap::new();
    for a in &p.grid.authority {
        by_authority.insert(
            a.key(),
            all.iter()
                .filter(|c| c.design.authority == *a && c.cases[i].survives())
                .count(),
        );
    }
    let front = frontier(all, &[i]);
    let eligible = all
        .iter()
        .filter(|c| c.cases[i].survives() && c.design.repair == Repair::Unit)
        .count();
    Ok(
        json!({"scenario":s,"device_ns":s.device.ns(),"model_survivors":survivors,"by_authority":by_authority,
        "unit_repair":eligible,"grouped_repair":survivors-eligible,"pareto":front,
        "observed_blockers":distribution(all,i),"counterfactuals":intervention_table(all.iter().map(|c|c.cases[i].fits)),
        "acquisition":acquisition::compare(&inputs,p.experiment_budget)?}),
    )
}

const AXES: [(&str, &[&str]); 7] = [
    ("authority", &["ordering", "cells", "disaggregation"]),
    ("placement", &["disaggregation", "repair"]),
    ("serving", &["history", "indexing", "fencing"]),
    ("terms", &["indexing", "history"]),
    ("indexed_eighths", &["indexing", "automation"]),
    ("repair_unit", &["repair", "history"]),
    ("priority", &["automation", "repair"]),
];

fn distinctions(p: &Plan, items: &[Candidate], index: &Value) -> Vec<Value> {
    let mut rows = vec![];
    for (axis, (name, mechanisms)) in AXES.iter().enumerate() {
        let mut pairs = 0;
        let mut changed = 0;
        let mut example = None;
        for (j, a) in items.iter().enumerate() {
            for b in &items[j + 1..] {
                let mut left = a.design.features();
                let right = b.design.features();
                left[axis] = right[axis];
                if left != right {
                    continue;
                }
                for (i, (x, y)) in a.cases.iter().zip(&b.cases).enumerate() {
                    pairs += 1;
                    if x.survives() == y.survives() {
                        continue;
                    }
                    changed += 1;
                    example.get_or_insert_with(|| {
                        let (good, bad) = if x.survives() { (a, b) } else { (b, a) };
                        json!({"scenario":p.scenarios[i].id,"survivor":good.id,"rejected":bad.id,
                            "limits":names(bad.cases[i].failures)})
                    });
                }
            }
        }
        let sources = index["sources"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| {
                s["mechanisms"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|v| v.as_str().is_some_and(|m| mechanisms.contains(&m)))
            })
            .map(|s| s["id"].clone())
            .collect::<Vec<_>>();
        rows.push(json!({"axis":name,"one_axis_pairs":pairs,"different_verdicts":changed,"example":example,"sources":sources}));
    }
    rows.sort_by_key(|v| std::cmp::Reverse(v["different_verdicts"].as_u64()));
    rows
}

fn experiments(items: &[Candidate], scenarios: &[Value]) -> Value {
    let population = scenarios
        .iter()
        .filter_map(|s| s["pareto"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .collect::<BTreeSet<_>>();
    let ids = |run| {
        items
            .iter()
            .filter(|v| {
                population.contains(v.id.as_str())
                    && matches!(v.design.serving, Serving::Run | Serving::Scan) == run
            })
            .map(|v| &v.id)
            .collect::<Vec<_>>()
    };
    let native = ids(true);
    let other = ids(false);
    json!([
        {"arm":"Native","modeled_controls":native},
        {"arm":"Renewable","modeled_controls":other},
        {"arm":"Learned","modeled_controls":other}
    ])
}

pub(super) fn study(
    p: &Plan,
    base: &frontier_space::Plan,
    designs: &[Design],
    index: &Value,
) -> Result<Value> {
    let all = designs
        .iter()
        .map(|d| Candidate::evaluate(p, base, *d))
        .collect::<Result<Vec<_>>>()?;
    let cases = (0..p.scenarios.len()).collect::<Vec<_>>();
    let scenarios = cases
        .iter()
        .map(|&i| scenario(p, &all, i))
        .collect::<Result<Vec<_>>>()?;
    let joint = all.iter().filter(|c| c.joint & 1 != 0).count();
    let pareto = frontier(&all, &cases);
    let lift = intervention_table(all.iter().map(|c| c.joint));
    let best = minimal(all.iter().fold(0, |set, c| set | c.joint));
    let rows = all.iter().map(Candidate::receipt).collect::<Vec<_>>();
    let axes = distinctions(p, &all, index);
    Ok(
        json!({"schema":"qoredb-goals/convergence/v1","qualification_evidence":false,"representative":false,
        "deployment_authorized":false,"status":if joint==0{"no_joint_model_fit"}else{"conditional_model_only"},
        "designs":all.len(),"cells":all.len()*cases.len(),"simulations":64*all.len()*cases.len(),
        "joint_model_survivors":joint,"joint_pareto":pareto,"joint_minimal_ideal":best,"joint_interventions":lift,
        "limit_bits":LEVERS,"cost_order":["space_bytes","directory_and_lane_memory","pool_bytes_30d","repair_ingress_bytes_30d","ordered_ns_per_s","peak_queue_ms"],
        "shortfall_order":["urgent","weekly"],"scenarios":scenarios,"distinctions":axes,
        "experiments":experiments(&all,&scenarios),"rows":rows,
        "obligations":[
            ["G01","maintenance and recovery","online ownership and autonomous progress"],
            ["G02","offered work, order and queues","committed useful work and latency tails"],
            ["G03","one ordered prefix and eight positions","strict serializability and power-loss durability"],
            ["G04","private version traffic","fork isolation, pinned retention and erasure"],
            ["G05","cold point traffic","actual hit, miss, denial and coverage"],
            ["G06","range traffic","pinned pages, late events and ties"],
            ["G07","ranked probes and fallback","corpus, permissions, ranking and freshness"],
            ["G08","history and replay traffic","transaction boundaries and live recovery"],
            ["G09","space, movement and acquisition controls","measured economic cost, energy and autonomous benefit"]
        ],
        "limits":[
            "Deterministic planning only. Neither ideal resource relief nor the protected-device sensitivity is evidence.",
            "All combinations retain the contract. Capacity across stages is necessary, never proof of an ACK, stability or correctness.",
            "Local trials test primary versus additional derived serving and rollback, not modeled authority, coding, scale or service guarantees."
        ]}),
    )
}
