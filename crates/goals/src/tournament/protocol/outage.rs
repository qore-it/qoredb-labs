//! Post-search intervention: remove current and private state providers together.
use super::*;
use crate::convergence::causal::portfolio::Book;
use crate::synthesis::certification::orders;

struct Standby {
    evidence: [Evidence; 2],
    parent: u64,
    epoch: u64,
    expected: String,
}

fn identity(anchor: Anchor) -> String {
    let mut raw = Vec::from(anchor.parent.to_be_bytes());
    raw.extend(anchor.epoch.to_be_bytes());
    raw.extend(anchor.cut);
    sha256_hex(&raw)
}

impl Standby {
    fn freeze(protocol: &Protocol, w: World, correlated: bool) -> Self {
        let anchor = w.anchor();
        let evidence = [0, 1].map(|side| {
            let mut e = Evidence::prepare(&protocol.kernel, side, protocol.plan.lanes[side], w);
            e.primary = None;
            e.private = None;
            if correlated {
                e.shadow = None;
                e.journal = None;
            }
            e
        });
        Self {
            evidence,
            parent: anchor.parent,
            epoch: anchor.epoch,
            expected: identity(anchor),
        }
    }

    fn resume(&self, p: &Protocol, order: Four) -> Attempt<(Ballot, Applied)> {
        let recover = |side: usize| {
            self.evidence[side]
                .recover(p.plan.lanes[side].gap)
                .ok_or(Refusal::Unavailable)
        };
        let cut = machine::scatter(p.plan.split, [recover(0)?, recover(1)?]);
        let anchor = Anchor {
            parent: self.parent,
            epoch: self.epoch,
            cut,
        };
        if identity(anchor) != self.expected {
            return Err(Refusal::Unbound);
        }
        let facts = [
            p.source(0, &self.evidence[0], order)?,
            p.source(1, &self.evidence[1], order)?,
        ];
        let request = Request {
            task: p.kernel.task,
            order,
            anchor,
        };
        let record = p.bind(request, facts)?;
        Ok((record, p.install(&record, anchor)?))
    }
}

#[derive(Debug, Serialize)]
pub struct Intervention {
    pub code: Code,
    pub independent: usize,
    pub waits: usize,
    pub correlated_waits: usize,
    pub fully_covered: bool,
    pub margin_ns: i64,
}

/// Reuse the original charges. This check cannot feed the proposal methods.
pub fn intervene(book: &mut Book, code: Code) -> Result<Intervention> {
    let plan = Plan::parse(code)?;
    let quote = book.quote(plan.cost())?;
    let [verified, waits, correlated] = coverage(code, &TASKS)?;
    Ok(Intervention {
        code: canonical(code)?,
        independent: verified,
        waits,
        correlated_waits: correlated,
        fully_covered: waits == 0,
        margin_ns: quote.best_margin_ns,
    })
}

pub(in crate::tournament) fn coverage(code: Code, tasks: &[Task]) -> Result<[usize; 3]> {
    let mut verified = 0;
    let mut waits = 0;
    let mut correlated = 0;
    let orders = orders();
    for &task in tasks {
        let p = Protocol::compile(task, code)?;
        for n in 0..81 {
            let w = World {
                early: [0; 4],
                current: oracle::state(n),
                fault: Fault::Clean,
                order: [0, 1, 2, 3],
            };
            let backup = Standby::freeze(&p, w, false);
            let lost = Standby::freeze(&p, w, true);
            for &order in &orders {
                ensure(
                    lost.resume(&p, order) == Err(Refusal::Unavailable),
                    "used missing backup",
                )?;
                correlated += 1;
                match backup.resume(&p, order) {
                    Ok((record, installed)) => {
                        ensure(
                            installed == oracle::replay(task, w.current, order)
                                && record.request.anchor == w.anchor(),
                            "wrong restore or changed parent",
                        )?;
                        recovery::check_retry(record, installed)?;
                        verified += 1;
                    }
                    Err(Refusal::Unavailable) => waits += 1,
                    Err(_) => return Err(GoalError::Invalid("unsafe paused-state program".into())),
                }
            }
        }
    }
    Ok([verified, waits, correlated])
}

#[test]
fn wrong_standby_state_is_not_a_valid_parent() {
    for gap in [3, 4] {
        let p = Protocol::compile(TASKS[5], [0, 0, 0, 1, 2, 2, gap, gap]).unwrap();
        let w = World {
            early: [0; 4],
            current: [1, 2, 0, 1],
            order: [0, 1, 2, 3],
            fault: Fault::Clean,
        };
        let mut copy = Standby::freeze(&p, w, false);
        assert!(copy.resume(&p, w.order).is_ok());
        if gap == 4 {
            copy.evidence[0].shadow = Some(0);
        } else {
            copy.evidence[0].journal.as_mut().unwrap().1[0] = None;
        }
        assert_eq!(copy.resume(&p, w.order), Err(Refusal::Unbound));
    }
}
