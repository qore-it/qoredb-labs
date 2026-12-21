use super::*;

#[derive(Clone, Copy, Eq, PartialEq)]
struct Instance {
    domain: u8,
    parent: u8,
    epoch: u8,
    request: u16,
    term: u8,
}

const PREFIX: Instance = Instance {
    domain: 1,
    parent: 3,
    epoch: 1,
    request: 801,
    term: 2,
};
const WITHDRAWN: Instance = Instance {
    parent: 4,
    epoch: 2,
    ..PREFIX
};

#[derive(Clone, Copy, Eq, PartialEq)]
struct Intent {
    key: Instance,
    value: u8,
    order: u8,
}

#[derive(Clone, Copy)]
struct Part {
    key: Instance,
    source: usize,
    label: u8,
    sealed: u8,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Vote {
    key: Instance,
    voter: usize,
    label: u8,
    order: u8,
    coverage: u8,
    policy: bool,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Applied {
    request: Intent,
    position: u8,
    event: Option<u8>,
}

impl Applied {
    fn retry(self, request: Intent) -> Option<Self> {
        (request == self.request).then_some(self)
    }
}

#[derive(Clone, Copy)]
struct Receipt {
    vote: Vote,
    // The immutable receipt is kept separately from the candidate bytes under challenge.
    bound: Vote,
}

#[derive(Clone, Copy)]
struct Closed {
    plan: Encoding,
    current: Instance,
    parts: [Option<Part>; 3],
}

impl Closed {
    fn prepare(plan: Encoding, intent: Intent) -> Self {
        let current = intent.key;
        let parts = std::array::from_fn(|i| {
            let label = plan.layout[i][intent.value as usize];
            (plan.ready & (1 << i) != 0).then_some(Part {
                key: current,
                source: i,
                label,
                sealed: label,
            })
        });
        Self {
            plan,
            current,
            parts,
        }
    }

    fn vote(&self, intent: Intent, voter: usize) -> Option<Receipt> {
        if intent.key != self.current {
            return None;
        }
        let vote = Vote {
            key: self.current,
            voter,
            label: self.plan.vote[voter][intent.value as usize],
            order: intent.order,
            coverage: self.plan.ready,
            policy: self.current.epoch == 2,
        };
        Some(Receipt { vote, bound: vote })
    }

    fn recover(&self, receipt: Receipt, voter: usize, visible: u8) -> Result<Applied> {
        let v = receipt.vote;
        ensure(
            v == receipt.bound
                && v.voter == voter
                && v.key == self.current
                && v.coverage == self.plan.ready
                && v.policy == (self.current.epoch == 2),
            "foreign, stale or unbound vote",
        )?;
        let mut parts = [None; 3];
        for (i, out) in parts.iter_mut().enumerate() {
            if visible & v.coverage & (1 << i) != 0 {
                let p = self.parts[i]
                    .ok_or_else(|| GoalError::Invalid("missing confirmed part".into()))?;
                ensure(
                    p.source == i && p.key == v.key && p.sealed == p.label,
                    "stale fragment identity",
                )?;
                *out = Some(p.label);
            }
        }
        let value = self.plan.decode(voter, v.label, parts)?;
        Ok(Applied {
            request: Intent {
                key: v.key,
                value,
                order: v.order,
            },
            position: v.key.parent + 1 + v.order,
            event: (!v.policy).then_some(value),
        })
    }
}

#[derive(Default, Serialize)]
struct Counts {
    cuts: u64,
    observed: u64,
    no_ballot: u64,
    exposed: u64,
    exact_retry: u64,
    mismatches: u64,
    negative_receipts: u64,
    blackout_waits: u64,
    blackout_safe: u64,
}

fn lost_reply(applied: Applied, request: Intent, stats: &mut Counts) -> Result<()> {
    ensure(
        applied.retry(request) == Some(applied),
        "lost acknowledged retry",
    )?;
    stats.exact_retry += 1;
    for altered in [
        Intent {
            value: request.value ^ 1,
            ..request
        },
        Intent {
            order: request.order ^ 1,
            ..request
        },
        Intent {
            key: Instance {
                request: 802,
                ..request.key
            },
            ..request
        },
    ] {
        ensure(applied.retry(altered).is_none(), "reused changed retry")?;
        stats.mismatches += 1;
    }
    Ok(())
}

fn pair(
    closed: Closed,
    request: Intent,
    loss: Loss,
    [a, b]: [usize; 2],
    stats: &mut Counts,
) -> Result<()> {
    let expected = Applied {
        request,
        position: request.key.parent + 1 + request.order,
        event: if request.key == WITHDRAWN {
            None
        } else {
            Some(request.value)
        },
    };
    let mut votes = [None; 3];
    let mut installed = [None; 3];
    for step in 0..5 {
        match step {
            1 | 2 => {
                let voter = if step == 1 { a } else { b };
                votes[voter] = closed.vote(request, voter);
            }
            3 | 4 => {
                ensure(
                    votes[a].is_some() && votes[b].is_some(),
                    "early application",
                )?;
                let voter = if step == 3 { a } else { b };
                installed[voter] = Some(
                    closed.recover(
                        votes[voter]
                            .ok_or_else(|| GoalError::Invalid("unaccepted application".into()))?,
                        voter,
                        7,
                    )?,
                );
            }
            _ => {}
        }
        let ack = installed[a].is_some() && installed[a] == installed[b];
        ensure(ack == (step == 4), "incorrect exposure boundary")?;
        for survivors in [3u8, 5, 6] {
            for stores in loss.storage(survivors) {
                stats.cuts += 1;
                let mut found = None;
                for (v, record) in votes.iter().enumerate() {
                    if survivors & (1 << v) == 0 {
                        continue;
                    }
                    if let Some(receipt) = record {
                        let view = closed.recover(*receipt, v, stores)?;
                        ensure(
                            view == expected && found.is_none_or(|old| old == view),
                            "conflicting survivor answers",
                        )?;
                        found = Some(view);
                        match closed.recover(*receipt, v, 0) {
                            Ok(value) => {
                                ensure(value == expected, "invented blackout data")?;
                                stats.blackout_safe += 1;
                            }
                            Err(_) => {
                                ensure(
                                    loss != Loss::Blackout && closed.plan.bits[v] < 2,
                                    "lost complete voter",
                                )?;
                                stats.blackout_waits += 1;
                            }
                        }
                    }
                }
                ensure(
                    found.is_some() == (step >= 2 || step == 1 && survivors & (1 << a) != 0),
                    "missing or invented acceptance",
                )?;
                if let Some(value) = found {
                    stats.observed += 1;
                    if ack {
                        stats.exposed += 1;
                        stats.negative_receipts += u64::from(value.event.is_none());
                        lost_reply(value, request, stats)?;
                    }
                } else {
                    stats.no_ballot += 1;
                }
            }
        }
    }
    Ok(())
}

fn challenge(plan: Encoding) -> Result<u64> {
    let intent = Intent {
        key: PREFIX,
        value: 2,
        order: 0,
    };
    let c = Closed::prepare(plan, intent);
    let r = c
        .vote(intent, 0)
        .ok_or_else(|| GoalError::Invalid("missing acceptance".into()))?;
    let mut bad = [r; 7];
    bad[0].vote.key.parent += 1;
    bad[1].vote.key.term += 1;
    bad[2].vote.key.domain += 1;
    bad[3].vote.key.epoch += 1;
    bad[4].vote.key.request += 1;
    bad[5].vote.coverage ^= 1;
    bad[6].vote.order ^= 1;
    for record in bad {
        ensure(
            c.recover(record, 0, 7).is_err(),
            "unbound mutation accepted",
        )?;
    }
    let revoked = Closed {
        current: WITHDRAWN,
        ..c
    };
    ensure(
        revoked.vote(intent, 0).is_none() && revoked.recover(r, 0, 7).is_err(),
        "stale grant reused",
    )?;
    let mut rejections = 9;
    for (i, p) in c.parts.iter().enumerate() {
        if let Some(part) = p {
            let mut stale = c;
            stale.parts[i] = Some(Part {
                key: WITHDRAWN,
                ..*part
            });
            ensure(stale.recover(r, 0, 7).is_err(), "borrowed another epoch")?;
            stale.parts[i] = Some(Part {
                label: part.label ^ 1,
                ..*part
            });
            ensure(stale.recover(r, 0, 7).is_err(), "changed fragment accepted")?;
            stale.parts[i] = None;
            ensure(
                stale.recover(r, 0, 7).is_err(),
                "unconfirmed data treated as durable",
            )?;
            rejections += 3;
        }
    }
    Ok(rejections)
}

pub(super) fn run(stripe: Layout) -> Result<Value> {
    let mut rows = vec![];
    for (name, layout) in [("stripe", stripe), ("replica", [[0, 1, 2, 3]; 3])] {
        for loss in Loss::ALL {
            let mut counts = Counts::default();
            let mut rejected = 0;
            for mask in 0..8 {
                let plan = synthesize(layout, mask, loss)?;
                rejected += challenge(plan)?;
                for key in [PREFIX, WITHDRAWN] {
                    for value in 0..4 {
                        for order in 0..2 {
                            let intent = Intent { key, value, order };
                            let closed = Closed::prepare(plan, intent);
                            for members in [[0, 1], [1, 0], [1, 2], [2, 1], [0, 2], [2, 0]] {
                                pair(closed, intent, loss, members, &mut counts)?;
                            }
                        }
                    }
                }
            }
            ensure(
                counts.observed + counts.no_ballot == counts.cuts
                    && counts.exact_retry * 5 == counts.cuts
                    && counts.mismatches == 3 * counts.exact_retry
                    && counts.negative_receipts * 2 == counts.exposed,
                "incomplete interruption schedule",
            )?;
            rows.push(json!({"layout":name,"loss":loss,"counts":counts,"refusals":rejected}));
        }
    }
    Ok(Value::Array(rows))
}
