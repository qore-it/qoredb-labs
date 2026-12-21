use super::{
    grammar::*,
    machine::{Fact, Kernel},
    *,
};
use std::sync::Arc;

pub(super) mod outage;
pub(super) mod overlap;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    Clean,
    LostLeft,
    LostRight,
    Reterm,
    Revoked,
    MissingInput,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    Invalid,
    Revoked,
    MissingInput,
    Unavailable,
    Ambiguous,
    Unbound,
}

type Attempt<T> = std::result::Result<T, Refusal>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Request {
    pub task: Task,
    pub order: Four,
    pub anchor: Anchor,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Anchor {
    pub parent: u64,
    pub epoch: u64,
    pub cut: Four,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Payload {
    Outcomes(Four),
    Inputs([Fact; 2]),
    Effects { decisions: Four, owners: [u8; 2] },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Ballot {
    pub request: Request,
    code: Code,
    payload: Payload,
}

impl Ballot {
    pub(super) fn effects(self) -> Option<(Four, [u8; 2])> {
        match self.payload {
            Payload::Effects { decisions, owners } => Some((decisions, owners)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Applied {
    pub decisions: Four,
    pub receipt_by_id: Four,
    pub feed: [Option<(u8, u8)>; 4],
    pub root: Four,
}

pub struct Protocol {
    pub(super) plan: Plan,
    pub(super) code: Code,
    pub(super) kernel: Arc<Kernel>,
}

#[derive(Clone, Copy)]
pub(super) struct World {
    pub early: Four,
    pub current: Four,
    pub order: Four,
    pub fault: Fault,
}

impl World {
    pub fn anchor(self) -> Anchor {
        Anchor {
            parent: 1 + u64::from(self.early != self.current),
            epoch: 1 + u64::from(self.fault == Fault::Reterm),
            cut: self.current,
        }
    }

    fn valid(self) -> bool {
        let mut sorted = self.order;
        sorted.sort_unstable();
        sorted == [0, 1, 2, 3]
            && self
                .early
                .into_iter()
                .zip(self.current)
                .all(|(a, b)| a < 3 && b < 3 && (a == 0 || a == b || a == 2 && b == 1))
    }

    fn changed(self) -> bool {
        self.early != self.current || self.fault == Fault::Reterm
    }

    fn lost(self, side: usize) -> bool {
        matches!(
            (self.fault, side),
            (Fault::LostLeft, 0) | (Fault::LostRight, 1)
        )
    }
}

/// A lost producer has no primary input. Backup evidence is independently removable.
struct Evidence {
    primary: Option<u8>,
    private: Option<u8>,
    changed: bool,
    shadow: Option<u8>,
    journal: Option<([u8; 2], [Option<u8>; 2])>,
}

impl Evidence {
    fn prepare(kernel: &Kernel, side: usize, lane: Lane, w: World) -> Self {
        let available = !w.lost(side) || lane.source == Source::Replica;
        let journal = (lane.gap == Repair::Replay).then(|| {
            let pair = |code: u8| [code / 3, code % 3];
            let base = pair(kernel.key(w.early, side));
            let tip = pair(kernel.key(w.current, side));
            (
                base,
                std::array::from_fn(|i| (base[i] != tip[i]).then_some(tip[i])),
            )
        });
        let shadow = (lane.gap == Repair::Shadow).then(|| kernel.key(w.current, side));
        Self {
            primary: available.then(|| kernel.key(w.current, side)),
            private: available.then(|| kernel.key(w.early, side)),
            changed: w.changed(),
            shadow,
            journal,
        }
    }

    fn recover(&self, repair: Repair) -> Option<u8> {
        match repair {
            Repair::Stop => None,
            Repair::Retry => self.primary,
            Repair::Shadow => self.shadow,
            Repair::Trust => self.private,
            Repair::Replay => {
                let (mut base, writes) = self.journal?;
                for (state, change) in base.iter_mut().zip(writes) {
                    if let Some(value) = change {
                        *state = value;
                    }
                }
                Some(base[0] * 3 + base[1])
            }
        }
    }
}

impl Protocol {
    pub fn compile(task: Task, code: Code) -> Result<Self> {
        let plan = Plan::parse(code)?;
        Self::link(Arc::new(Kernel::compile(task, plan.split)?), code)
    }

    pub(super) fn link(kernel: Arc<Kernel>, code: Code) -> Result<Self> {
        let plan = Plan::parse(code)?;
        ensure(kernel.split == plan.split, "wrong protocol template")?;
        Ok(Self {
            plan,
            code: canonical(code)?,
            kernel,
        })
    }

    /// The output is a candidate decision in the model, never a quorum ACK.
    pub fn decide(&self, early: Four, current: Four, order: Four, fault: Fault) -> Attempt<Four> {
        let world = World {
            early,
            current,
            order,
            fault,
        };
        let vote = self.propose(world)?;
        Ok(self.install(&vote, world.anchor())?.decisions)
    }

    fn source(&self, side: usize, evidence: &Evidence, order: Four) -> Attempt<Fact> {
        let Lane { source, gap } = self.plan.lanes[side];
        let before = matches!(source, Source::Early | Source::Symbol);
        let raw = if before {
            evidence.private.filter(|_| !evidence.changed)
        } else {
            evidence.primary
        }
        .or_else(|| evidence.recover(gap))
        .ok_or(Refusal::Unavailable)?;
        Ok(match source {
            Source::Symbol => Fact::Symbol(self.kernel.symbol(side, raw)),
            Source::LocalVerdicts => Fact::Verdicts(self.kernel.private(side, raw, order)),
            _ => Fact::Raw(raw),
        })
    }

    pub(super) fn propose(&self, w: World) -> Attempt<Ballot> {
        if !w.valid() {
            return Err(Refusal::Invalid);
        }
        match w.fault {
            Fault::Revoked => return Err(Refusal::Revoked),
            Fault::MissingInput => return Err(Refusal::MissingInput),
            _ => {}
        }
        let request = Request {
            task: self.kernel.task,
            order: w.order,
            anchor: w.anchor(),
        };
        let prepared =
            [0, 1].map(|side| Evidence::prepare(&self.kernel, side, self.plan.lanes[side], w));
        let facts = [
            self.source(0, &prepared[0], w.order)?,
            self.source(1, &prepared[1], w.order)?,
        ];
        self.bind(request, facts)
    }

    fn bind(&self, request: Request, facts: [Fact; 2]) -> Attempt<Ballot> {
        let decide = || {
            self.kernel
                .run(facts, request.order)
                .ok_or(Refusal::Ambiguous)
        };
        let payload = match self.plan.seal {
            Seal::Outcomes => Payload::Outcomes(decide()?),
            Seal::Inputs => Payload::Inputs(facts),
            Seal::Effects => {
                let decisions = decide()?;
                Payload::Effects {
                    decisions,
                    owners: self.prepare_effects(request, decisions),
                }
            }
        };
        Ok(Ballot {
            request,
            code: self.code,
            payload,
        })
    }

    fn prepare_effects(&self, r: Request, d: Four) -> [u8; 2] {
        let mut masks = [0; 2];
        for (i, &id) in r.order.iter().enumerate() {
            if d[i] == 0
                && let Some(key) = r.task.actions[id as usize].write
            {
                let right = !super::machine::LEFT[self.plan.split].contains(&usize::from(key));
                masks[usize::from(right)] |= 1 << i;
            }
        }
        masks
    }

    pub(super) fn install(&self, record: &Ballot, anchor: Anchor) -> Attempt<Applied> {
        let r = record.request;
        if r.task != self.kernel.task || record.code != self.code || anchor != r.anchor {
            return Err(Refusal::Unbound);
        }
        let decisions = match record.payload {
            Payload::Inputs(facts) => self.kernel.run(facts, r.order).ok_or(Refusal::Ambiguous)?,
            Payload::Outcomes(d) => d,
            Payload::Effects { decisions, owners } => {
                if owners != self.prepare_effects(r, decisions) {
                    return Err(Refusal::Unbound);
                }
                decisions
            }
        };
        self.materialize(r, decisions)
    }

    fn materialize(&self, r: Request, decisions: Four) -> Attempt<Applied> {
        let mut receipt_by_id = [0; 4];
        let mut root = r.anchor.cut;
        let mut feed = [None; 4];
        for (i, id) in r.order.into_iter().enumerate() {
            receipt_by_id[id as usize] = i as u8 + 1;
            if decisions[i] == 0 {
                let key = r.task.actions[id as usize].write.ok_or(Refusal::Invalid)?;
                feed[i] = Some((id, key));
                if !self.plan.fields {
                    root[key as usize] = 1;
                }
            }
        }
        if self.plan.fields {
            for (_, k) in feed.iter().flatten() {
                root[*k as usize] = 1;
            }
        }
        Ok(Applied {
            decisions,
            receipt_by_id,
            feed,
            root,
        })
    }
}

#[test]
fn a_missing_primary_cannot_be_used_to_reconstruct_its_own_backup() {
    let w = World {
        early: [0; 4],
        current: [2, 1, 0, 0],
        order: [0, 1, 2, 3],
        fault: Fault::LostLeft,
    };
    for remedy in [3, 4] {
        let p = Protocol::compile(TASKS[2], [0, 0, 0, 0, 3, 0, remedy, 0]).unwrap();
        let mut saved = Evidence::prepare(&p.kernel, 0, p.plan.lanes[0], w);
        assert!(saved.primary.is_none() && saved.private.is_none());
        assert!(p.source(0, &saved, w.order).is_ok());
        saved.shadow = None;
        saved.journal = None;
        assert_eq!(p.source(0, &saved, w.order), Err(Refusal::Unavailable));
    }
}

impl Applied {
    pub(super) fn retry(&self, r: Request, id: usize, action: Action) -> Option<(u8, u8)> {
        if r.task.actions.get(id) != Some(&action) {
            return None;
        }
        let position = self.receipt_by_id[id];
        Some((position, self.decisions[usize::from(position - 1)]))
    }
}
