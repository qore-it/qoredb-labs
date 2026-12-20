use super::{grammar::*, machine::Kernel, protocol::World, recovery::Crashes, *};
use crate::synthesis::certification::orders;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Debug, Default, Serialize)]
pub(super) struct Check {
    pub trials: u64,
    pub wrong: u64,
    pub unavailable: u64,
    pub unbound: u64,
    pub fenced: u64,
    pub witness: Option<Value>,
    pub failures: [bool; 2],
    pub crashes: Vec<Crashes>,
}

impl Check {
    pub fn safe(&self) -> bool {
        self.wrong == 0 && self.unbound == 0 && self.unavailable == 0
    }
}

pub(super) struct Suite {
    kernels: Vec<Vec<Arc<Kernel>>>,
    orders: Vec<Four>,
}

impl Suite {
    pub fn new(tasks: &[Task]) -> Result<Self> {
        ensure(!tasks.is_empty(), "empty challenge")?;
        let kernels = tasks
            .iter()
            .map(|&t| {
                (0..3)
                    .map(|s| Kernel::compile(t, s).map(Arc::new))
                    .collect::<Result<_>>()
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            kernels,
            orders: orders(),
        })
    }

    pub fn templates(&self) -> Vec<Value> {
        self.kernels
            .iter()
            .flatten()
            .map(|k| {
                json!({
                    "name":k.task.name,"split":k.split,"symbols":k.symbols(),
                    "entries":k.entries(),"packed_bytes":k.entries()*3+18,"input_transitions":324
                })
            })
            .collect()
    }

    pub fn run(&self, code: Code) -> Result<Check> {
        let plan = Plan::parse(code)?;
        let mut result = Check::default();
        for row in &self.kernels {
            let protocol = Protocol::link(row[plan.split].clone(), code)?;
            for n in 0..81 {
                let base = oracle::state(n);
                for &order in &self.orders {
                    let expected = oracle::replay(protocol.kernel.task, base, order);
                    for (early, fault) in [
                        (base, Fault::Clean),
                        ([0; 4], Fault::Clean),
                        (base, Fault::LostLeft),
                        (base, Fault::LostRight),
                        ([0; 4], Fault::LostLeft),
                        ([0; 4], Fault::LostRight),
                        (base, Fault::Reterm),
                    ] {
                        let w = World {
                            early,
                            current: base,
                            order,
                            fault,
                        };
                        let attempt = protocol
                            .propose(w)
                            .and_then(|v| protocol.install(&v, w.anchor()));
                        result.trials += 1;
                        let mut unbound = false;
                        for (i, lane) in plan.lanes.iter().enumerate() {
                            let stale = matches!(lane.source, Source::Symbol | Source::Early)
                                && (early != base || fault == Fault::Reterm);
                            let lost = (i == 0 && fault == Fault::LostLeft)
                                || (i == 1 && fault == Fault::LostRight);
                            unbound |= stale && !lost && lane.gap == Repair::Trust;
                            if (stale || lost)
                                && lane.source != Source::Replica
                                && !matches!(lane.gap, Repair::Shadow | Repair::Replay)
                            {
                                result.failures[i] = true;
                            }
                        }
                        let reason = match attempt {
                            Err(_) => {
                                result.unavailable += 1;
                                "unavailable"
                            }
                            Ok(v) if v != expected => {
                                result.wrong += 1;
                                "wrong_result"
                            }
                            Ok(_) if unbound => {
                                result.unbound += 1;
                                "stale_evidence"
                            }
                            _ => continue,
                        };
                        if result.witness.is_none() {
                            result.witness = Some(
                                json!({"task":protocol.kernel.task.name,"order":order,
                                "early":early,"parent":base,"fault":fault,"reason":reason,
                                "expected":expected.decisions,"observed":attempt.map(|x|x.decisions)}),
                            );
                        }
                    }
                }
            }
            for (fault, want) in [
                (Fault::Revoked, Refusal::Revoked),
                (Fault::MissingInput, Refusal::MissingInput),
            ] {
                for &order in &self.orders {
                    ensure(
                        protocol.decide([0; 4], [0; 4], order, fault) == Err(want),
                        "premature decision",
                    )?;
                    result.fenced += 1;
                }
            }
            if result.safe() {
                result.crashes.push(recovery::challenge(&protocol)?);
            }
        }
        Ok(result)
    }
}
