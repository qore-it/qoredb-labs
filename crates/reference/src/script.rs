//! The workload describes client intents, not outcomes read from storage.
use crate::oracle::Oracle;
use qoredb::{
    Receipt, StoreId, VersionId,
    handoff::branches::{Action, Edit, Request, Rule, Select, Write},
    quorum::{Batch, Command, Mode, Transaction, Verdict},
};
use qoredb_reference::{Result, checked, local::Service, view};
use serde::{Deserialize, Serialize};

pub const FINAL: u64 = 80;
pub const GROUPS: u64 = 12;
pub const FIRST: u64 = 25;
pub const OWNERS: [u32; 3] = [0, 7, 8];

pub fn actor(branch: u32) -> u32 {
    OWNERS[branch as usize]
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Outcome {
    pub intent: Command,
    pub receipt: Receipt,
    pub verdict: Option<Verdict>,
}
impl Outcome {
    pub fn effects(&self) -> &[Write] {
        match &self.intent.request.action {
            Action::Update(writes) if self.verdict.is_none_or(|v| v == Verdict::Committed) => {
                writes
            }
            _ => &[],
        }
    }
    pub fn useful(&self) -> u64 {
        self.effects()
            .iter()
            .filter_map(|w| w.edit.text())
            .map(|s| s.len() as u64)
            .sum()
    }
}

pub struct History {
    pub oracle: Oracle,
    pub log: Vec<Outcome>,
    pub id: StoreId,
    policy: u64,
    last_mixed: u64,
    width: u64,
}
impl History {
    pub fn new(id: StoreId) -> Self {
        Self {
            oracle: Oracle::new(),
            log: vec![],
            id,
            policy: 0,
            last_mixed: FINAL - 8,
            width: 4,
        }
    }

    pub fn add(&mut self, x: Outcome) -> Result<()> {
        let slot = self.oracle.through() + 1;
        let (branch, at, action, expected) = step(slot, self.last_mixed, self.width)?;
        let base = &x.intent.request.base;
        if base.branch != branch
            || base.cut.domain != self.id
            || base.cut.through != at
            || base.cut.group != at
            || base.cut.checkpoint != at + 2
            || base.cut.epoch != 1
            || base.policy != self.policy
            || x.intent.actor != actor(branch)
            || x.intent.request.id != request_id(slot)
            || x.intent.request.action != action
            || x.verdict != expected
            || x.receipt
                != (Receipt {
                    store_id: self.id,
                    sequence: slot,
                    events: x.effects().len() as u16,
                })
        {
            return Err(format!(
                "outcome differs from expected serial history at {slot}: {:?}",
                x.receipt
            ));
        }
        if matches!(action, Action::Policy(_)) {
            self.policy = slot;
        }
        if expected.is_none_or(|v| v == Verdict::Committed) {
            self.oracle.accept(slot, &x.intent.request);
        } else {
            self.oracle.advance(slot);
        }
        self.log.push(x);
        Ok(())
    }

    pub fn rebuild(id: StoreId, log: &[Outcome]) -> Result<Self> {
        let mut history = Self::new(id);
        for x in log {
            history.add(x.clone())?;
        }
        if history.oracle.through() != FINAL {
            return Err("short reference history".into());
        }
        Ok(history)
    }

    pub fn direct(&mut self, leader: &mut Service, slot: u64) -> Result<Command> {
        let intent = command_at(leader, slot, self.last_mixed)?;
        let receipt = checked(leader.commit(&intent))?;
        self.add(Outcome {
            intent: intent.clone(),
            receipt,
            verdict: None,
        })?;
        if leader.head().slot != slot {
            return Err("direct commit lost order".into());
        }
        Ok(intent)
    }

    pub fn prefix(id: StoreId, log: &[Outcome], groups: u64) -> Result<Self> {
        Self::scheduled(id, log, groups, 4)
    }

    pub fn scheduled(id: StoreId, log: &[Outcome], groups: u64, width: u64) -> Result<Self> {
        if !matches!(width, 4 | 8) || !(1..=480 / width).contains(&groups) {
            return Err("outside supported history depth".into());
        }
        let mut h = Self::new(id);
        h.last_mixed = FIRST - 1 + groups * width;
        h.width = width;
        for row in log {
            h.add(row.clone())?;
        }
        Ok(h)
    }

    pub fn accept_group(&mut self, group: Vec<Command>, batch: &Batch) -> Result<()> {
        if !matches!(group.len(), 4 | 8)
            || group.len() > self.width as usize
            || batch.outcomes.len() != group.len()
            || batch.reused.len() != group.len()
            || batch.reused.contains(&true)
        {
            return Err("incomplete or duplicate cohort".into());
        }
        for (intent, d) in group.into_iter().zip(&batch.outcomes) {
            self.add(Outcome {
                intent,
                receipt: d.receipt,
                verdict: Some(d.verdict),
            })?;
        }
        Ok(())
    }
}

fn request_id(slot: u64) -> u64 {
    260_000 + slot
}
fn document(key: u8, time: i64, text: &str) -> Write {
    Write {
        key,
        time,
        edit: Edit::Put(text.into()),
    }
}
fn update(data: &[(u8, i64, &str)]) -> Action {
    Action::Update(data.iter().map(|&(k, t, v)| document(k, t, v)).collect())
}

pub fn generated(slot: u64, key: u8) -> String {
    let mut state = slot * 257 + u64::from(key) + 17;
    let mut out = format!(
        "{} branch {slot} key {key} ",
        if (slot + u64::from(key)).is_multiple_of(3) {
            "blue"
        } else {
            "red"
        }
    );
    while out.len() < 472 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let c = if slot < 49 {
            b'x'
        } else {
            b'!' + (state % 90) as u8
        };
        out.push(char::from(if c == b'"' || c == b'\\' { b'~' } else { c }));
    }
    out
}

fn step(slot: u64, last_mixed: u64, width: u64) -> Result<(u32, u64, Action, Option<Verdict>)> {
    let mut branch = 0;
    let mut at = slot.checked_sub(1).ok_or("zero slot")?;
    let mut verdict = None;
    if (11..=18).contains(&slot) || (FIRST..=last_mixed).contains(&slot) {
        at = match slot {
            11..=14 => 10,
            15..=18 => 14,
            _ => FIRST - 1 + width * ((slot - FIRST) / width),
        };
        verdict = Some(match slot {
            12 | 16 => Verdict::Conflict,
            13 | 18 => Verdict::ReadOnly,
            14 | 17 => Verdict::Exists,
            _ => Verdict::Committed,
        });
    }
    let template = if slot < FIRST {
        slot
    } else if slot <= last_mixed {
        FIRST
    } else {
        72 + (slot - last_mixed)
    };
    let action = match template {
        1 => update(&[
            (0, 100, "red apple"),
            (1, 110, "red red pear"),
            (8, 120, "blue berry"),
            (9, 130, "red berry"),
        ]),
        2 => update(&[
            (2, 105, "red plum"),
            (3, 140, "red apple plum"),
            (10, 150, "green"),
            (11, 125, "red berry"),
        ]),
        3 => update(&[(4, 160, "red orchard"), (12, 150, "lime green")]),
        4 | 5 => {
            at = 2;
            let child = (slot - 3) as u32;
            Action::Fork {
                child,
                owner: actor(child),
            }
        }
        6 | 7 => {
            branch = (slot - 5) as u32;
            update(&[
                (
                    0,
                    20,
                    if slot == 6 {
                        "red private east"
                    } else {
                        "blue private west"
                    },
                ),
                (9, 21, "private orchard"),
            ])
        }
        8 => update(&[(0, 300, "blue current"), (9, 230, "red ninth")]),
        9 => update(&[(0, 20, "red corrected"), (9, 20, "blue corrected")]),
        10 => update(&[(0, 20, "blue choose-nine"), (9, 20, "red tied")]),
        11 => update(&[(0, 200, "red dynamic"), (9, 201, "green companion")]),
        12 => update(&[(1, 205, "must abort")]),
        13 => Action::Update(vec![]),
        14 => update(&[(0, 0, "duplicate")]),
        15 => update(&[(16, 3, "red late insert"), (17, 4, "green insert")]),
        16 => update(&[(1, 50, "phantom lost")]),
        17 => update(&[(16, 6, "duplicate insert")]),
        18 => {
            branch = 1;
            Action::Update(vec![])
        }
        19..=22 => {
            let child = slot < 21;
            branch = u32::from(child);
            let edit = if slot % 2 == 1 {
                Edit::Delete("withdrawn".into())
            } else {
                Edit::Restore("red restored".into())
            };
            Action::Update(vec![Write {
                key: if child { 0 } else { 8 },
                time: slot as i64,
                edit,
            }])
        }
        23 => update(&[(
            26,
            10,
            "green green green green green green green green green green green green",
        )]),
        24 => update(&[(31, 12, "red temporary")]),
        25..=72 => {
            let g = (slot - FIRST) / 4;
            let i = ((slot - FIRST) % 4) as u8;
            if i == 3 {
                branch = 1 + (g % 2) as u32;
            }
            let keys = [i, 9 + i, 32 + 2 * i, 33 + 2 * i];
            let time = if g.is_multiple_of(3) {
                20
            } else {
                (g * 13 + 5) as i64
            };
            Action::Update(
                keys.into_iter()
                    .map(|k| document(k, time, &generated(slot, k)))
                    .collect(),
            )
        }
        73 => {
            branch = 1;
            update(&[(0, 1, "red private after repair"), (41, 0, "new voter")])
        }
        74 => Action::Policy(Rule::Deny(9, true)),
        75 => Action::Policy(Rule::Block(1, true)),
        76 => Action::Policy(Rule::Block(1, false)),
        77 => Action::Policy(Rule::Deny(9, false)),
        78 => Action::Policy(Rule::Erase(31)),
        79 => update(&[(0, 200, "red final tie"), (9, 400, "blue final")]),
        80 => {
            branch = 2;
            update(&[(0, 1, "green west"), (42, 15, "red end")])
        }
        _ => return Err("outside scheduled history".into()),
    };
    Ok((branch, at, action, verdict))
}

pub fn command(leader: &Service, slot: u64) -> Result<Command> {
    command_at(leader, slot, FINAL - 8)
}

pub(crate) fn command_at(leader: &Service, slot: u64, last_mixed: u64) -> Result<Command> {
    let (branch, at, action, verdict) = step(slot, last_mixed, 4)?;
    if verdict.is_some() {
        return Err("expected interactive decision".into());
    }
    let actor = actor(branch);
    let base = view(leader, actor, branch, Some(at))?;
    Ok(Command {
        actor,
        request: Request {
            id: request_id(slot),
            base,
            action,
        },
    })
}

fn observe(
    leader: &Service,
    t: &mut Transaction,
    oracle: &Oracle,
    key: u8,
) -> Result<Option<String>> {
    let p = checked(leader.point(t, key, Select::Latest))?;
    if p.document != oracle.point(t.view(), key, Select::Latest) {
        return Err("incorrect observation".into());
    }
    Ok(p.document.and_then(|v| v.edit.text().map(String::from)))
}

pub fn prepare(
    leader: &Service,
    oracle: &Oracle,
    first: u64,
) -> Result<(Vec<Transaction>, Vec<Command>)> {
    window(leader, oracle, first, 4)
}

pub fn window(
    leader: &Service,
    oracle: &Oracle,
    first: u64,
    width: u64,
) -> Result<(Vec<Transaction>, Vec<Command>)> {
    if !matches!(width, 4 | 8) {
        return Err("invalid cohort width".into());
    }
    let mut clients = vec![];
    let mut group = vec![];
    for slot in first..first + width {
        let (branch, at, action, _) = step(slot, first + width - 1, width)?;
        let actor = actor(branch);
        let id = request_id(slot);
        let mut t = checked(leader.begin(actor, branch, id))?;
        if t.view().cut.through != at || at != oracle.through() {
            return Err("transaction began at the wrong prefix".into());
        }
        match slot {
            11 => {
                let text = observe(leader, &mut t, oracle, 0)?.ok_or("missing dynamic input")?;
                let key = if text.ends_with("choose-nine") { 9 } else { 8 };
                if observe(leader, &mut t, oracle, key)?.as_deref() != Some("red tied") {
                    return Err("dynamic branch diverged".into());
                }
            }
            12 | 13 | 18 => {
                observe(leader, &mut t, oracle, if slot == 13 { 3 } else { 0 })?;
            }
            16 => {
                let span = checked(leader.range(&mut t, 16, 18, Select::Effective(4)))?;
                if !span.items.is_empty() {
                    return Err("expected gap before concurrent insertion".into());
                }
            }
            _ => {}
        }
        let Action::Update(writes) = &action else {
            return Err("unexpected operation".into());
        };
        for w in writes {
            let v = w.edit.text().ok_or("interactive writes require values")?;
            if matches!(slot, 14 | 15 | 17) {
                checked(t.insert(w.key, w.time, v))?;
            } else {
                checked(t.put(w.key, w.time, v))?;
            }
        }
        group.push(Command {
            actor,
            request: Request {
                id,
                base: t.view().clone(),
                action,
            },
        });
        clients.push(t);
    }
    Ok((clients, group))
}

pub fn group(history: &mut History, leader: &mut Service, first: u64) -> Result<Vec<Transaction>> {
    let (clients, group) = prepare(leader, &history.oracle, first)?;
    let batch = checked(leader.certify(Mode::Ordered, &clients))?;
    history.accept_group(group, &batch)?;
    let head = leader.head().clone();
    let retry = checked(leader.certify(Mode::Ordered, &clients))?;
    if retry.outcomes != batch.outcomes || retry.reused != [true; 4] || leader.head() != &head {
        return Err("retry changed certified decisions".into());
    }
    Ok(clients)
}

pub fn exact(slot: u64) -> Select {
    Select::Exact(VersionId {
        transaction: slot,
        ordinal: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use qoredb_reference::local::Local;
    #[test]
    fn ordered_groups_resolve_stale_reads_and_preserve_abort_receipts() {
        let temp = tempfile::tempdir().unwrap();
        let mut local = Local::create(&temp.path().join("domain"), [10, 20, 30]).unwrap();
        let mut h = History::new(local.config().domain);
        for s in 1..=10 {
            h.direct(local.service_mut(), s).unwrap();
        }
        group(&mut h, local.service_mut(), 11).unwrap();
        group(&mut h, local.service_mut(), 15).unwrap();
        let count = h
            .log
            .iter()
            .filter(|v| v.verdict == Some(Verdict::Conflict))
            .count();
        assert_eq!(count, 2);
        assert_eq!(local.head().slot, 18);
        assert_eq!(local.voters().unwrap().len(), 3);
    }
}
