use super::{
    evaluation::{Check, Suite},
    grammar::*,
    *,
};
use crate::convergence::causal::portfolio::{Book, Cost, Quote};
use serde_json::{Value, json};
use std::collections::BTreeMap;

impl Plan {
    pub fn cost(self) -> Cost {
        let mut units = match self.seal {
            Seal::Outcomes => 0,
            Seal::Inputs => 1,
            Seal::Effects => 4,
        };
        let mut bodies = if self.seal == Seal::Outcomes { 0 } else { 2 };
        let mut shadow = 0;
        let mut network = false;
        let mut retry = false;
        let mut generated = false;
        for lane in self.lanes {
            units += u64::from(lane.source != Source::Replica);
            units += u64::from(matches!(lane.gap, Repair::Retry | Repair::Shadow));
            bodies += u64::from(lane.gap == Repair::Replay);
            shadow += u64::from(lane.gap == Repair::Shadow);
            network |= matches!(lane.source, Source::Pull | Source::LocalVerdicts);
            generated |= matches!(lane.source, Source::Symbol | Source::LocalVerdicts);
            retry |= lane.gap == Repair::Retry;
        }
        let prepare = u64::from(self.seal == Seal::Effects);
        Cost {
            fields: self.fields,
            fold: self.fold,
            rounds: u64::from(network) + u64::from(retry) + prepare,
            extra_wire: units * 256,
            extra_pass: units * 1024 + u64::from(generated) * 4096 + shadow * 1024,
            extra_bodies: bodies,
            stages: prepare,
            hot_bytes: units * 256,
        }
    }

    pub fn flow(self) -> Vec<&'static str> {
        let mut steps = vec!["close_external_inputs", "verify_predecessor"];
        if self
            .lanes
            .iter()
            .any(|l| matches!(l.source, Source::Early | Source::Symbol))
        {
            steps.push("private_owner_encoders");
        }
        steps.push("select_order_and_check_authority");
        if !self.fold {
            steps.push("separate_offer");
        }
        steps.push("collect_or_repair_evidence");
        match self.seal {
            Seal::Outcomes => steps.extend(["validate", "accept_outcomes"]),
            Seal::Inputs => steps.extend(["accept_transcripts", "deterministic_replay"]),
            Seal::Effects => {
                steps.extend(["validate", "prepare_both_effects", "accept_common_close"])
            }
        }
        steps.extend([
            "apply_majority",
            "ack",
            "current_confirmation",
            if self.fields {
                "selected_fields"
            } else {
                "materialized_view"
            },
            "verify_and_drain",
        ]);
        steps
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Feedback {
    pub reward: i32,
    pub broken: [bool; 2],
    pub ambiguous: bool,
    pub fit: bool,
}

#[derive(Serialize)]
pub(super) struct Evaluation {
    pub code: Code,
    pub plan: Plan,
    pub cost: Cost,
    pub development: Check,
    pub challenge: Option<Check>,
}

pub(super) struct Arena {
    pub dev: Suite,
    pub proposals: BTreeMap<Code, Evaluation>,
    pub prices: BTreeMap<Cost, Quote>,
    book: Book,
}

impl Arena {
    pub fn new(book: Book, development: &[Task]) -> Result<Self> {
        Ok(Self {
            dev: Suite::new(development)?,
            book,
            proposals: BTreeMap::new(),
            prices: BTreeMap::new(),
        })
    }

    pub fn feedback(&mut self, code: Code) -> Result<Feedback> {
        ensure(canonical(code)? == code, "noncanonical program")?;
        if !self.proposals.contains_key(&code) {
            let plan = Plan::parse(code)?;
            let cost = plan.cost();
            let development = self.dev.run(code)?;
            if !self.prices.contains_key(&cost) {
                let price = self.book.quote(cost)?;
                ensure(
                    (price.fits != 0) == (price.best_margin_ns >= 0),
                    "inconsistent joint price",
                )?;
                self.prices.insert(cost, price);
            }
            self.proposals.insert(
                code,
                Evaluation {
                    code,
                    plan,
                    cost,
                    development,
                    challenge: None,
                },
            );
        }
        let case = &self.proposals[&code];
        let c = &case.development;
        let price = &self.prices[&case.cost];
        let fit = c.safe() && price.fits > 0;
        let reward = if c.wrong > 0 || c.unbound > 0 {
            -100
        } else if c.unavailable > 0 {
            -45 - (50 * c.unavailable / c.trials) as i32
        } else if !fit {
            10
        } else {
            75 + (price.best_margin_ns / 80).min(25) as i32
        };
        Ok(Feedback {
            reward,
            broken: c.failures,
            ambiguous: c.unavailable != 0 && c.failures == [false; 2],
            fit,
        })
    }

    pub fn challenge(&mut self, suite: &Suite, code: Code) -> Result<bool> {
        let entry = self
            .proposals
            .get_mut(&code)
            .ok_or_else(|| GoalError::Invalid("unfrozen program".into()))?;
        if entry.challenge.is_none() {
            entry.challenge = Some(suite.run(code)?);
        }
        Ok(entry.development.safe()
            && entry.challenge.as_ref().is_some_and(Check::safe)
            && self.prices[&entry.cost].fits > 0)
    }

    pub fn inventory(&self) -> Value {
        let prices = self
            .prices
            .iter()
            .map(|(c, q)| json!({"cost":c,"quote":q}))
            .collect::<Vec<_>>();
        let programs = self
            .proposals
            .values()
            .map(|p| json!({"program":p,"flow":p.plan.flow()}))
            .collect::<Vec<_>>();
        json!({"quotes":prices,"programs":programs})
    }
}

#[test]
fn control_costs_follow_the_instructions() {
    let [outcomes, inputs, effects, symbols] =
        CONTROLS.map(|code| Plan::parse(code).unwrap().cost());
    assert_eq!(
        outcomes,
        Cost {
            fold: true,
            ..Cost::default()
        }
    );
    assert_eq!(
        (inputs.extra_wire, inputs.extra_bodies, inputs.stages),
        (256, 2, 0)
    );
    assert_eq!(
        (
            effects.rounds,
            effects.stages,
            effects.extra_bodies,
            effects.fold
        ),
        (2, 1, 4, false)
    );
    assert_eq!(
        (symbols.rounds, symbols.extra_wire, symbols.extra_pass),
        (0, 1024, 10240)
    );
}
