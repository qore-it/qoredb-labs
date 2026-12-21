//! Derive the bill from the required work, not from an incumbent's total.
use super::{
    grammar::{self, Plan, Repair, Seal, Source},
    machine::Kernel,
    *,
};
use crate::convergence::causal::portfolio::inventory::{self, Row};
use std::collections::BTreeSet;

mod audit;
mod graph;
mod price;
mod proof;
mod ranking;
mod surface;
mod trials;
pub use price::explain;
pub use surface::admission;

pub const PLAN: &[u8] = include_bytes!("../../../../docs/research/obligations-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/obligations-protocol.md");
const SOURCES: &[u8] = include_bytes!("../../../../docs/research/obligations-sources.md");
const PRIOR: &[u8] = include_bytes!("../../../../docs/research/tournament-074.json");
const SHORTLIST: &[u8] = include_bytes!("../../tests/fixtures/tournament-074.json");
const OPTIONS: [[u8; 2]; 5] = [[0, 0], [2, 3], [2, 4], [3, 4], [1, 3]];

pub const FRESH: [Task; 6] = [
    Task {
        name: "bypass",
        actions: [
            put(3, 0, 2, true),
            put(0, 8, 1, true),
            read(0, 5),
            put(4, 0, 0, false),
        ],
    },
    Task {
        name: "stair",
        actions: [
            put(0, 1, 1, false),
            put(0, 2, 2, false),
            put(0, 4, 3, false),
            put(0, 8, 0, false),
        ],
    },
    Task {
        name: "duet",
        actions: [
            read(9, 0),
            read(0, 6),
            put(2, 0, 3, true),
            put(4, 0, 0, true),
        ],
    },
    Task {
        name: "fork_join",
        actions: [
            put(0, 7, 3, true),
            read(1, 6),
            put(0, 8, 2, false),
            read(8, 0),
        ],
    },
    Task {
        name: "collision",
        actions: [
            put(1, 2, 3, true),
            put(0, 12, 3, true),
            put(8, 5, 0, true),
            put(1, 0, 2, true),
        ],
    },
    Task {
        name: "correction",
        actions: [read(3, 4), read(4, 8), read(0, 9), put(1, 0, 0, false)],
    },
];

/// Generate the exact product after discarding physically dead splits.
pub fn codes() -> Vec<Code> {
    let mut values = BTreeSet::new();
    for seal in 0..3 {
        for split in 0..3 {
            for fields in 0..2 {
                for [a, x] in OPTIONS {
                    for [b, y] in OPTIONS {
                        let c = [seal, split, fields, u8::from(seal != 2), a, b, x, y];
                        values.insert(grammar::canonical(c).expect("bounded grammar"));
                    }
                }
            }
        }
    }
    values.into_iter().collect()
}

fn parse(code: Code) -> Result<Plan> {
    let p = Plan::parse(code)?;
    ensure(
        grammar::canonical(code)? == code
            && p.fold == (p.seal != Seal::Effects)
            && (0..2).all(|s| OPTIONS.contains(&[code[s + 4], code[s + 6]])),
        "not an admissible obligation recipe",
    )?;
    Ok(p)
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Demand {
    direct: u64,
    pull: u64,
    passes: u64,
}

impl Demand {
    fn for_task(task: Task, p: Plan) -> Result<Self> {
        let kernel = Kernel::compile(task, p.split)?;
        let mut latest = 0;
        let mut effective = 0;
        for a in task.actions {
            latest |= a.latest;
            effective |= a.effective;
            if let Some(k) = a.write
                && a.insert
            {
                latest |= 1 << k;
            }
        }
        let mut demand = Self {
            direct: 0,
            pull: 0,
            passes: 0,
        };
        let mut total = 0;
        for i in 0..4 {
            let side = usize::from(!super::machine::LEFT[p.split].contains(&i));
            let n = 2 * u64::from(((latest >> i) & 1) + ((effective >> i) & 1));
            total += n;
            match p.lanes[side].source {
                Source::Replica => demand.direct += n,
                Source::Pull => demand.pull += n,
                Source::Symbol => demand.passes = kernel.passes as u64,
                _ => {}
            }
        }
        ensure(total >= 4, "task does not cover the inherited probe floor")?;
        Ok(demand)
    }
}

fn contract(inputs: [&[u8]; 8]) -> Result<Value> {
    let p: Value = serde_json::from_slice(PLAN)?;
    let prior: Value = serde_json::from_slice(PRIOR)?;
    let shortlist: Value = serde_json::from_slice(SHORTLIST)?;
    let graphs = FRESH.map(|t| {
        t.actions
            .map(|a| (a.latest, a.effective, a.write, a.insert))
    });
    ensure(
        p["schema"] == "qoredb-goals/obligations-plan/v1"
            && p["task"] == prior["task"]
            && p["protocol_sha256"] == sha256_hex(PROTOCOL)
            && p["sources_sha256"] == sha256_hex(SOURCES)
            && p["prior_note_sha256"] == sha256_hex(PRIOR)
            && p["prior_plan_sha256"] == sha256_hex(super::PLAN)
            && p["shortlist_sha256"] == sha256_hex(SHORTLIST)
            && p["prior_report_sha256"] == prior["evidence_sha256"]
            && p["prior_report_sha256"] == shortlist["report_sha256"]
            && p["sources"] == json!(OPTIONS)
            && p["checks_ns"] == json!([100, 200])
            && p["lanes"] == json!([1, 2])
            && p["independent_vote"] == json!([false, true])
            && p["contexts"] == 4
            && p["reserve_percent"] == 20
            && p["positions"] == 8
            && p["seal_period"] == 3
            && p["tasks"] == json!(FRESH.map(|t| t.name))
            && p["graphs"] == json!(graphs)
            && p["qualification_evidence"] == false,
        "changed obligation plan or prior",
    )?;
    super::search::partition(&TASKS, &FRESH)?;
    super::validate(inputs)?;
    Ok(p)
}

pub fn run(inputs: [&[u8]; 8]) -> Result<Value> {
    let plan = contract(inputs)?;
    let layout = layout::space(inputs[0], inputs[1], inputs[2])?;
    let mut market = surface::Surface::new(&layout, inputs[0])?;
    let admission = market.separate()?;
    let regression = trials::regression()?;
    let recipes = codes();
    ensure(recipes.len() == 442, "changed recipe set")?;
    let frozen = digest_of(&recipes)?;
    let suite = super::evaluation::Suite::new(&FRESH)?;
    let projection = trials::projections()?;
    let sharing = proof::check()?;
    let evidence = recipes
        .iter()
        .map(|&c| trials::run(&suite, c))
        .collect::<Result<Vec<_>>>()?;
    let (summary, profiles) = ranking::evaluate(&mut market, &evidence)?;
    let mut examples = vec![];
    for code in [
        surface::SHADOW,
        surface::TRANSCRIPT,
        CONTROLS[2],
        CONTROLS[3],
    ] {
        for parallel in [false, true] {
            let binding = admission["blocking"][0]["binding"]["row"]
                .as_u64()
                .ok_or_else(|| GoalError::Invalid("no admission witness".into()))?
                as usize;
            examples.push(explain(
                FRESH[0],
                code,
                &market.rows[binding],
                [500, 500, 32, 500, 16_000, 1_000, 200],
                1,
                parallel,
            )?);
        }
    }
    let mandatory = crate::qoredb_gate()
        .checks
        .into_iter()
        .filter(|c| c.mandatory)
        .map(|c| c.id)
        .collect::<Vec<_>>();
    ensure(
        mandatory.len() == 49 && digest_of(&recipes)? == frozen,
        "gate or proposal set changed",
    )?;
    let mut report = json!({
        "schema":"qoredb-goals/obligations/v1","plan":plan,"plan_sha256":sha256_hex(PLAN),
        "frozen_sha256":frozen,"admission":admission,"regression":regression,"projection":projection,
        "summary":summary,"unverified_mandatory_checks":mandatory,"templates":suite.templates(),
        "qualification_evidence":false,"deployment_authorized":false,"representative":false,
        "promotion":false,"hardware_verified":false,"measured_replacement":false
    });
    report["inventory"] = json!({"rows":market.rows,"grid":market.grid,"calendars":market.cold});
    report["examples"] = Value::Array(examples);
    report["sharing"] = sharing;
    report["trials"] = json!(evidence);
    report["profiles"] = profiles;
    ensure(
        serde_json::to_vec(&report)?.len() <= 4 << 20,
        "obligations report exceeds 4 MiB",
    )?;
    Ok(report)
}

pub fn verify(inputs: [&[u8]; 8], raw: &[u8], pin: &str) -> Result<Value> {
    ensure(
        !raw.is_empty() && raw.len() <= 4 << 20 && sha256_hex(raw) == pin,
        "obligations digest changed",
    )?;
    let report = run(inputs)?;
    ensure(
        serde_json::to_vec(&report)? == raw,
        "obligation replay differs",
    )?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fresh_graphs_exclude_old_workloads_and_keep_the_collision() {
        super::super::search::partition(&TASKS, &FRESH).unwrap();
        assert!(super::super::search::partition(&TASKS, &[TASKS[5]]).is_err());
        trials::regression().unwrap();
        trials::projections().unwrap();
    }

    #[test]
    fn malformed_rows_and_unearned_shortcuts_are_not_priced() {
        let row = Row {
            label: "bad".into(),
            g: 0,
            pending: false,
            late: false,
            budget: 1,
            count: 0,
            checks: 0,
            caller: 0,
            wire_ns: 0,
            h: 0,
            probes: 0,
            reads: 0,
            wire_bytes: 0,
        };
        assert!(explain(FRESH[0], CONTROLS[0], &row, [1; 7], 1, false).is_err());
        for code in [
            [1, 2, 0, 1, 0, 0, 0, 0],
            [2, 0, 0, 1, 0, 0, 0, 0],
            [0, 0, 0, 1, 3, 3, 1, 1],
            [5; 8],
        ] {
            assert!(parse(code).is_err());
        }
        for lanes in [0, 3] {
            assert!(graph::Graph::compile(parse(surface::SHADOW).unwrap(), lanes, false).is_err());
        }
    }
}
