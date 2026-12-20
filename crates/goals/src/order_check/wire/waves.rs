//! Bind private preparation, each single majority release and the following public read.
use super::*;
use crate::order_check::{history::waves::Expected, waves::storage};
use order::wave::{Path as Schedule, Sample, Shape, Step, WIDTH};
use vote::incremental::physical;

mod layout;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::order_check) struct Layout {
    pub pending: bool,
    pub slices: bool,
    pub grant: bool,
}

#[derive(Default)]
pub(in crate::order_check) struct Charges {
    pub bytes: u64,
    pub caller: u64,
    pub waiting: u64,
    pub release: u64,
    pub voting: u64,
    pub application: u64,
    pub ledger: u64,
    pub no_commit: u64,
}

struct Replay<'a> {
    sample: &'a Sample,
    h: &'a Expected,
    config: &'a Value,
    volumes: &'a mut [Option<Value>; 2],
    remaining: &'a [Pair],
    after: u64,
    bill: Charges,
    mode: Layout,
    nonce: u64,
}

pub(in crate::order_check) fn pending_layout(calls: &[(Value, Value)]) -> Result<()> {
    require(calls.len() == 9, "pending reply window width changed")?;
    let view = calls.first().ok_or_else(|| bad("missing pending view"))?;
    require(
        view.0
            .get("Read")
            .and_then(|read| read.get(2))
            .and_then(|select| select.get("View"))
            .is_some()
            && view
                .1
                .get("Answer")
                .and_then(|answer| answer.get("View"))
                .is_some(),
        "pending reply does not begin with view",
    )?;
    let observe = calls.get(1).ok_or_else(|| bad("missing pending observe"))?;
    require(
        observe.0.get("Observe").is_some()
            && observe
                .1
                .get("Answer")
                .and_then(|answer| answer.get("Point"))
                .is_some(),
        "pending reply lacks observe after view",
    )?;
    for call in calls.iter().skip(2) {
        require(call == view, "pending reply views do not match")?;
    }
    Ok(())
}

fn plain(p: &Pair, probes: u64) -> Result<()> {
    require(p.vote.is_none(), "vote timing on a nonvoting exchange")?;
    physical(p, probes, Value::Null)?;
    cut::work(p, 0, 0, 0, 0)
}

impl<'a> Replay<'a> {
    fn take(&mut self, n: usize, deadline: u64) -> Result<&'a [Pair]> {
        let (items, rest) = self
            .remaining
            .split_at_checked(n)
            .ok_or_else(|| bad("incomplete wave round"))?;
        self.after = round(items, n, self.after)?;
        require(self.after <= deadline, "response after phase boundary")?;
        self.remaining = rest;
        Ok(items)
    }

    fn status(&mut self, p: &Pair, actual: &Value, g: usize) -> Result<()> {
        let owners = &actual["volumes"];
        let [a, b]: [[u8; 16]; 2] = serde_json::from_value(owners.clone())?;
        let m = p.member;
        require(
            m < 2
                && a != b
                && self.volumes[m].get_or_insert_with(|| owners.clone()) == owners
                && *actual == storage::state(self.sample, self.h, self.config, m, owners, g)?,
            "unselected root, changed membership or tentative state",
        )
    }

    fn local(&mut self, call: &Value, answer: &Value, deadline: u64) -> Result<()> {
        let p = self
            .take(1, deadline)?
            .first()
            .ok_or_else(|| bad("missing local read"))?;
        plain(p, 0)?;
        require(
            p.member == 0 && &p.call == call && &p.reply == answer,
            "read, late input or feed changed",
        )
    }

    fn read(&mut self, g: usize, call: &Value, answer: &Value, deadline: u64) -> Result<()> {
        for p in self.take(3, deadline)? {
            plain(p, 0)?;
            require(p.call == "Inspect", "missing read barrier")?;
            if p.member < 2 {
                let status = &p.reply["Status"][0];
                self.status(p, status, g)?;
                require(
                    p.reply == json!({"Status":[status,0]}),
                    "invalid read barrier",
                )?;
            }
        }
        self.local(call, answer, deadline)
    }

    fn prepare(&mut self, g: usize, step: &Step, token: &str, ordinal: usize) -> Result<()> {
        let s = self.sample;
        let h = self.h;
        let run = &h.runs[g];
        let inline = s.case.path == Schedule::InlineSeal;
        if g == 0 || !s.case.advance() {
            let inputs: Vec<_> = if s.case.advance() {
                h.runs.iter().map(|r| &r.inputs).collect()
            } else {
                vec![&run.inputs]
            };
            let (call, slices_body) = if inline {
                if self.mode.slices {
                    let (call, body) = layout::slices(run)?;
                    (call, Some(body))
                } else {
                    (json!({"Offer":[run.parent,"InlineSeal",run.inputs]}), None)
                }
            } else {
                (json!({"StageWaves":[run.parent,inputs]}), None)
            };
            for p in self.take(3, step.launched_ns)? {
                require(p.call == call, "wrong supplied inputs or speculative width")?;
                plain(
                    p,
                    if inline {
                        number(&run.plan["work"], "probes")?
                    } else {
                        0
                    },
                )?;
                if let Some(body) = slices_body {
                    layout::slices_bound(p, self.config, body)?;
                }
                if p.member == 2 {
                    require(p.reply.is_null(), "unavailable member replied")?;
                    continue;
                }
                if inline {
                    let status = &p.reply["Offered"][0];
                    self.status(p, status, g)?;
                    require(
                        p.reply == json!({"Offered":[status,token,run.plan["work"]]}),
                        "inline offer changed",
                    )?;
                } else {
                    let copy = storage::image(s, p.member, g)?;
                    require(
                        p.reply == json!({"Scheduled":[run.parent,token]})
                            && p.start <= copy.fork[0]
                            && copy.fork[1] <= p.end,
                        "unbound train or fork outside staging",
                    )?;
                }
            }
        }
        self.after = step.launched_ns;
        if !inline {
            for p in self.take(2, step.release_ns)? {
                plain(p, 0)?;
                require(
                    p.call == json!({"AwaitWave":[run.parent,token,ordinal]})
                        && p.reply == json!({"Available":[run.parent,token,ordinal]})
                        && storage::image(s, p.member, g)?.ready <= p.end,
                    "missing ready cut",
                )?;
            }
        }
        self.bill.waiting += step.release_ns - step.launched_ns;
        self.after = step.release_ns;
        Ok(())
    }

    fn release(&mut self, g: usize, step: &Step, token: &str, ordinal: usize) -> Result<()> {
        let run = &self.h.runs[g];
        let inline = self.sample.case.path == Schedule::InlineSeal;
        let call = if inline {
            json!({"Publish":[run.parent,token]})
        } else {
            json!({"VoteWave":[run.parent,token,ordinal]})
        };
        let cost = if inline {
            json!({"bindings":WIDTH,"changed":0,"positions":0,"rereads":0,"reused":true,"touched":0,"writes":0})
        } else {
            Value::Null
        };
        let mut adjusted = 0;
        let mut slowest = 0;
        let votes = self.take(2, step.ack_ns)?;
        for p in votes {
            require(
                p.call == call && p.reply == json!({"Certified":[run.tip,run.plan]}),
                "changed order or vote",
            )?;
            physical(p, 0, cost.clone())?;
            cut::work(p, 0, step.members[p.member].vote_bytes, 0, 0)?;
            let t = vote::check_clock(p, inline)?;
            let [a, b] = t.ledger;
            let overlap = t
                .draft
                .map_or(0, |[x, y]| y.min(b).saturating_sub(x.max(a)));
            adjusted = adjusted.max(p.end - ((b - a) - overlap));
            slowest = slowest.max(b - a);
        }
        let remove = self.after - adjusted;
        self.bill.voting += self.after - votes[0].start;
        let applied = self.take(2, step.ack_ns)?;
        for p in applied {
            require(
                p.vote.is_none()
                    && p.call == json!({"LearnRun":[run.tip,[0,1]]})
                    && p.reply == json!({"Closed":[run.tip,run.receipts]}),
                "unverified activation or mixed majority",
            )?;
            physical(
                p,
                if inline {
                    0
                } else {
                    number(&run.plan["work"], "probes")?
                },
                Value::Null,
            )?;
            cut::work(p, 0, 0, 1, step.members[p.member].vote_bytes)?;
            let earlier = if g == 0 {
                0
            } else {
                self.sample.steps[g - 1].members[p.member].retire_ns
            };
            require(
                step.members[p.member].retire_ns - earlier <= p.end - p.start,
                "retirement crossed activation",
            )?;
        }
        self.bill.application += self.after - applied[0].start;
        self.bill.ledger += slowest;
        self.bill.release += step.ack_ns - step.release_ns;
        self.bill.no_commit += step.ack_ns - step.release_ns - remove;
        self.after = step.ack_ns;
        Ok(())
    }

    fn step(&mut self, g: usize, step: &Step) -> Result<()> {
        let h = self.h;
        let s = self.sample;
        let run = &h.runs[g];
        let from = self.after;
        let calls = h.calls.get(g).ok_or_else(|| bad("missing reply calls"))?;
        let pending = if self.mode.pending && g > 0 {
            pending_layout(calls)?;
            true
        } else {
            false
        };
        for (index, (call, answer)) in calls.iter().enumerate() {
            if pending && (3..9).contains(&index) {
                self.local(call, answer, step.inputs_ns)?;
            } else {
                let grouped = pending && (2..9).contains(&index);
                if self.mode.grant && !grouped && layout::is_view(call) {
                    layout::grant(self, g, call, answer, step.inputs_ns)?;
                } else {
                    self.read(g, call, answer, step.inputs_ns)?;
                }
            }
        }
        self.bill.caller += step.inputs_ns - from;
        self.after = step.inputs_ns;
        let (token, ordinal) = if s.case.path == Schedule::InlineSeal {
            (&h.offers[g], 0)
        } else if s.case.advance() {
            (&h.trains[0], g)
        } else {
            (&h.singles[g], 0)
        };
        self.prepare(g, step, token, ordinal)?;
        self.release(g, step, token, ordinal)?;
        let view = |i: usize| json!({"branch":0,"cut":h.pins[i*WIDTH],"policy":0});
        let upper = view(g + 1);
        let current = json!({"Read":[run.tip,0,{"View":[0,null]}]});
        let current_answer = json!({"Answer":{"View":upper}});
        if self.mode.grant {
            layout::grant(self, g + 1, &current, &current_answer, step.read_ns)?;
        } else {
            self.read(g + 1, &current, &current_answer, step.read_ns)?;
        }
        let follow = json!({"Read":[run.tip,0,{"Follow":[view(g),upper,WIDTH]}]});
        let page = json!({"view":upper,"query":null,"items":h.pages[g],"next":null});
        self.read(
            g + 1,
            &follow,
            &json!({"Answer":{"Feed":page}}),
            step.read_ns,
        )?;
        self.after = step.end_ns;
        Ok(())
    }
}

pub(in crate::order_check) fn audit(
    trace: &[Exchange],
    sample: &Sample,
    h: &Expected,
    config: &Value,
    volumes: &mut [Option<Value>; 2],
) -> Result<Charges> {
    audit_mode(
        trace,
        sample,
        h,
        config,
        volumes,
        Layout {
            pending: false,
            slices: false,
            grant: false,
        },
    )
}

pub(in crate::order_check) fn audit_pending(
    trace: &[Exchange],
    sample: &Sample,
    h: &Expected,
    config: &Value,
    volumes: &mut [Option<Value>; 2],
    pending: bool,
) -> Result<Charges> {
    audit_mode(
        trace,
        sample,
        h,
        config,
        volumes,
        Layout {
            pending,
            slices: false,
            grant: false,
        },
    )
}

pub(in crate::order_check) fn audit_layout(
    trace: &[Exchange],
    sample: &Sample,
    h: &Expected,
    config: &Value,
    volumes: &mut [Option<Value>; 2],
    mode: Layout,
) -> Result<Charges> {
    audit_mode(trace, sample, h, config, volumes, mode)
}

pub(in crate::order_check) fn rank_calls(
    trace: &[Exchange],
    sample: &Sample,
    h: &Expected,
    config: &Value,
    volumes: &[Option<Value>; 2],
    probes: &[(Value, Value, u64, u64)],
) -> Result<()> {
    require(
        trace.len() == 8 && probes.len() == 2,
        "incomplete rank trace",
    )?;
    let mut ops = vec![];
    let mut at = sample.drained_ns;
    for e in trace {
        let p = parse(e, config)?;
        require(
            at <= p.start && p.start < p.end,
            "invalid current probe clock",
        )?;
        at = p.start;
        ops.push(p);
    }
    let mut owners = volumes.clone();
    let mut replay = Replay {
        sample,
        h,
        config,
        volumes: &mut owners,
        remaining: &ops,
        after: sample.drained_ns,
        bill: Charges::default(),
        mode: Layout::default(),
        nonce: 0,
    };
    let mut previous = sample.drained_ns;
    for (call, answer, start, duration) in probes {
        let end = start
            .checked_add(*duration)
            .ok_or_else(|| bad("rank clock overflow"))?;
        require(
            previous <= *start && end <= 120_000_000_000,
            "unbounded or overlapping current probes",
        )?;
        replay.after = *start;
        replay.read(3, call, answer, end)?;
        previous = end;
    }
    require(
        replay.remaining.is_empty() && &owners == volumes,
        "additional current probe or changed owners",
    )
}

fn audit_mode(
    trace: &[Exchange],
    sample: &Sample,
    h: &Expected,
    config: &Value,
    volumes: &mut [Option<Value>; 2],
    mode: Layout,
) -> Result<Charges> {
    if mode.pending {
        require(
            sample.case.shape == Shape::Reply && sample.case.path == Schedule::InlineSeal,
            "pending audit only for inline reply windows",
        )?;
    }
    let mut last = sample.start_ns;
    let mut ops = vec![];
    let mut bytes = 0;
    for e in trace {
        let p = parse_wire(e, config, mode.slices, mode.grant)?;
        require(
            last <= p.start && p.start <= p.end && p.end <= sample.drained_ns,
            "unordered or unbounded exchange",
        )?;
        last = p.start;
        bytes += p.bytes;
        ops.push(p);
    }
    let mut replay = Replay {
        sample,
        h,
        config,
        volumes,
        remaining: &ops,
        after: sample.start_ns,
        bill: Charges {
            bytes,
            ..Charges::default()
        },
        mode,
        nonce: layout::first_nonce(sample.case.shape),
    };
    for (g, step) in sample.steps.iter().enumerate() {
        replay.step(g, step)?;
    }
    require(replay.remaining.is_empty(), "unaccounted exchanges")?;
    Ok(replay.bill)
}
