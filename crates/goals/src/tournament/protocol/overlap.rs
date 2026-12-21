//! Two durable acceptances can race two private validations of a closed transcript.
use super::*;
use crate::synthesis::certification::orders;

#[derive(Clone, Copy)]
struct Private {
    input: Ballot,
    decisions: Four,
}

impl Private {
    fn check(p: &Protocol, b: Ballot) -> Attempt<Self> {
        let Payload::Inputs(facts) = b.payload else {
            return Err(Refusal::Invalid);
        };
        let decisions = p
            .kernel
            .run(facts, b.request.order)
            .ok_or(Refusal::Ambiguous)?;
        Ok(Self {
            input: b,
            decisions,
        })
    }
}

#[derive(Default)]
struct Pair {
    durable: [Option<Ballot>; 2],
    checked: [Option<Private>; 2],
    applied: [Option<Applied>; 2],
}

impl Pair {
    fn apply(&mut self, p: &Protocol, a: Anchor, voter: usize) -> Attempt<Applied> {
        let [Some(left), Some(right)] = self.durable else {
            return Err(Refusal::Unavailable);
        };
        let [Some(v0), Some(v1)] = self.checked else {
            return Err(Refusal::Unavailable);
        };
        if left != right
            || left.code != p.code
            || left.request.task != p.kernel.task
            || left != v0.input
            || right != v1.input
            || left.request.anchor != a
            || v0.decisions != v1.decisions
        {
            return Err(Refusal::Unbound);
        }
        let value = p.materialize(left.request, v0.decisions)?;
        self.applied[voter] = Some(value);
        Ok(value)
    }

    fn visible(&self) -> Option<Applied> {
        self.applied[0].filter(|&v| self.applied[1] == Some(v))
    }
}

pub(in crate::tournament) fn challenge(code: Code, tasks: &[Task]) -> Result<usize> {
    if Plan::parse(code)?.seal != Seal::Inputs {
        return Ok(0);
    }
    let mut schedules = 0;
    let events = orders();
    for &task in tasks {
        let p = Protocol::compile(task, code)?;
        let invalid = || GoalError::Invalid("input validation or replay failed".into());
        for &order in &events {
            let w = World {
                early: [0; 4],
                current: [2, 1, 0, 1],
                fault: Fault::LostRight,
                order,
            };
            let anchor = w.anchor();
            let ballot = p.propose(w).map_err(|_| invalid())?;
            let want = oracle::replay(task, w.current, order);
            let recovery = p.install(&ballot, anchor).map_err(|_| invalid())?;
            ensure(recovery == want, "crash before validation changed replay")?;
            for &sequence in &events {
                let mut pair = Pair::default();
                for (i, event) in sequence.into_iter().enumerate() {
                    let v = (event % 2) as usize;
                    if event < 2 {
                        pair.durable[v] = Some(ballot);
                    } else {
                        pair.checked[v] = Some(Private::check(&p, ballot).map_err(|_| invalid())?);
                    }
                    let result = pair.apply(&p, anchor, 0);
                    ensure(
                        pair.visible().is_none()
                            && if i == 3 {
                                result == Ok(want)
                            } else {
                                result == Err(Refusal::Unavailable) && pair.applied == [None, None]
                            },
                        "published before both branches joined",
                    )?;
                }
                ensure(
                    pair.apply(&p, anchor, 1) == Ok(want) && pair.visible() == Some(recovery),
                    "private validation disagrees with recovered application",
                )?;
                schedules += 1;
            }
            let private = Private::check(&p, ballot).map_err(|_| invalid())?;
            let mut pair = Pair {
                durable: [Some(ballot); 2],
                checked: [Some(private); 2],
                ..Pair::default()
            };
            let mut altered = [private; 5];
            altered[0].input.request.anchor.epoch += 1;
            altered[1].input.request.anchor.parent += 1;
            altered[2].input.request.order.swap(0, 1);
            altered[3].decisions[0] ^= 1;
            altered[4].input.request.task.actions[0].latest ^= 1;
            for wrong in altered {
                pair.checked[1] = Some(wrong);
                ensure(
                    pair.apply(&p, anchor, 0) == Err(Refusal::Unbound) && pair.visible().is_none(),
                    "stale or corrupt private work reused",
                )?;
            }
        }
    }
    Ok(schedules)
}
