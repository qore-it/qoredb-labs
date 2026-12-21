use super::{
    super::{evaluation::Suite, oracle, protocol::outage},
    *,
};
use crate::synthesis::certification::orders;
use std::collections::BTreeMap;

#[derive(Serialize)]
pub(super) struct Trial {
    pub code: Code,
    pub demands: Vec<Demand>,
    pub trials: u64,
    pub fenced: u64,
    pub cuts: usize,
    pub majorities: usize,
    pub exposed: usize,
    pub rival: usize,
    pub max_positions: u32,
    pub independent: usize,
    pub waits: usize,
    pub correlated_waits: usize,
    pub races: usize,
}

pub(super) fn run(suite: &Suite, code: Code) -> Result<Trial> {
    let p = parse(code)?;
    let case = suite.run(code)?;
    ensure(
        case.safe()
            && case.witness.is_none()
            && case.trials == 81 * 24 * 6 * 7
            && case.fenced == 6 * 24 * 2
            && case.crashes.len() == 6,
        "failed semantic, refusal or crash case",
    )?;
    let [independent, waits, correlated_waits] = outage::coverage(code, &FRESH)?;
    ensure(
        independent + waits == 81 * 24 * 6
            && correlated_waits == 81 * 24 * 6
            && (waits == 0) == p.lanes.iter().all(|l| l.source != Source::Replica),
        "unverified fallback availability",
    )?;
    let demands = FRESH
        .into_iter()
        .map(|t| Demand::for_task(t, p))
        .collect::<Result<Vec<_>>>()?;
    Ok(Trial {
        races: super::super::protocol::overlap::challenge(code, &FRESH)?,
        code,
        demands,
        trials: case.trials,
        fenced: case.fenced,
        independent,
        waits,
        correlated_waits,
        cuts: case.crashes.iter().map(|c| c.cuts).sum(),
        majorities: case.crashes.iter().map(|c| c.majorities).sum(),
        exposed: case.crashes.iter().map(|c| c.exposed).sum(),
        rival: case.crashes.iter().map(|c| c.rival).sum(),
        max_positions: case
            .crashes
            .iter()
            .map(|c| c.max_positions)
            .max()
            .unwrap_or_default(),
    })
}

/// Predicate results, not whole old keys, must determine the decision and the write stream.
pub(super) fn projections() -> Result<Value> {
    let mut result = vec![];
    for task in FRESH {
        let mut classes = BTreeMap::new();
        let mut merged = 0;
        for state in (0..81).map(oracle::state) {
            let obs = task.actions.map(|a| {
                let mut read = [false; 8];
                for (i, k) in state.iter().enumerate() {
                    if a.latest & (1 << i) != 0 || a.insert && a.write == Some(i as u8) {
                        read[i] = *k != 0;
                    }
                    if a.effective & (1 << i) != 0 {
                        read[i + 4] = *k == 1;
                    }
                }
                read
            });
            for order in orders() {
                let value = oracle::replay(task, state, order);
                let outputs = (value.decisions, value.receipt_by_id, value.feed);
                if let Some(old) = classes.insert((obs, order), outputs) {
                    ensure(
                        old == outputs,
                        "removed predicate changes the ordered history",
                    )?;
                    merged += 1;
                }
                let mut root = state;
                for &(_, k) in value.feed.iter().flatten() {
                    root[k as usize] = 1;
                }
                ensure(
                    root == value.root,
                    "overlay does not preserve untouched keys",
                )?;
            }
        }
        result.push(
            json!({"name":task.name,"checked":81*24,"classes":classes.len(),"merged":merged}),
        );
    }
    Ok(json!(result))
}

pub(super) fn regression() -> Result<Value> {
    let mixed = TASKS[5];
    let code = [1, 1, 0, 0, 3, 4, 3, 3];
    let order = [1, 2, 0, 3];
    let states = [[1, 0, 0, 0], [1, 2, 0, 0]];
    let p = Protocol::compile(mixed, code)?;
    let answers = states.map(|state| oracle::replay(mixed, state, order).decisions);
    let right = states.map(|state| p.kernel.private(1, p.kernel.key(state, 1), order));
    ensure(
        answers == [[2, 2, 0, 2], [2, 2, 2, 2]]
            && right == [[3, 0, 2, 0]; 2]
            && states
                .into_iter()
                .all(|s| p.decide(s, s, order, Fault::Clean) == Err(Refusal::Ambiguous)),
        "lost mixed verdict collision",
    )?;
    Ok(
        json!({"code":code,"order":order,"states":states,"right":right,"required":answers,
        "regression_only":true,"ambiguous":true}),
    )
}
