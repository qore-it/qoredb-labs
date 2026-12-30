//! Concrete ordered history used by the striped-vote model.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Key = String;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Select {
    Latest,
    Effective(i64),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Edit {
    Put(String),
    Delete,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct VersionId {
    pub sequence: u64,
    pub ordinal: u16,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Stored {
    pub id: VersionId,
    pub time: i64,
    pub edit: Edit,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Cell {
    Absent,
    Present {
        id: VersionId,
        time: i64,
        text: String,
    },
    Deleted {
        id: VersionId,
        time: i64,
    },
}

impl Cell {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Present { text, .. } => Some(text),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PointRead {
    pub key: Key,
    pub select: Select,
    pub observed: Cell,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RangeRead {
    pub start: Key,
    pub end: Key,
    pub select: Select,
    pub observed: Vec<(Key, Cell)>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Write {
    pub key: Key,
    pub time: i64,
    pub edit: Edit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub branch: u32,
    pub through: u64,
    pub policy: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub actor: u32,
    pub id: u64,
    pub base: View,
    pub points: Vec<PointRead>,
    pub ranges: Vec<RangeRead>,
    pub writes: Vec<Write>,
    pub unique: Vec<Key>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Verdict {
    Committed,
    ReadOnly,
    Conflict,
    Exists,
    Policy,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    pub sequence: u64,
    pub events: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    pub verdict: Verdict,
    pub receipt: Receipt,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub request: Request,
    pub decision: Decision,
    pub reused: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WindowRecord {
    pub schema: String,
    pub domain: u64,
    pub term: u64,
    pub parent: u64,
    pub policy: u64,
    pub entries: Vec<Entry>,
}

impl WindowRecord {
    pub fn finish(domain: u64, term: u64, parent: u64, policy: u64, entries: Vec<Entry>) -> Self {
        Self {
            schema: "qoredb-goals/stripes-window/v1".into(),
            domain,
            term,
            parent,
            policy,
            entries,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    Invalid,
    Limit,
    Mismatch,
    Stale,
}

#[derive(Clone, Debug, Default)]
pub struct Branch {
    pub versions: BTreeMap<Key, Vec<Stored>>,
}

impl Branch {
    fn observe(&self, key: &str, select: Select, through: u64) -> Cell {
        let Some(versions) = self.versions.get(key) else {
            return Cell::Absent;
        };
        let mut chosen: Option<&Stored> = None;
        for stored in versions.iter().filter(|v| v.id.sequence <= through) {
            let better = match chosen {
                None => match select {
                    Select::Latest => true,
                    Select::Effective(at) => stored.time <= at,
                },
                Some(old) => match select {
                    Select::Latest => {
                        (stored.id.sequence, stored.id.ordinal) > (old.id.sequence, old.id.ordinal)
                    }
                    Select::Effective(at) => {
                        stored.time <= at
                            && (old.time > at
                                || (stored.time, stored.id.sequence, stored.id.ordinal)
                                    > (old.time, old.id.sequence, old.id.ordinal))
                    }
                },
            };
            if better {
                chosen = Some(stored);
            }
        }
        match chosen {
            None => Cell::Absent,
            Some(Stored {
                id,
                time,
                edit: Edit::Put(text),
            }) => Cell::Present {
                id: *id,
                time: *time,
                text: text.clone(),
            },
            Some(Stored {
                id,
                time,
                edit: Edit::Delete,
            }) => Cell::Deleted {
                id: *id,
                time: *time,
            },
        }
    }

    fn range(&self, start: &str, end: &str, select: Select, through: u64) -> Vec<(Key, Cell)> {
        self.versions
            .iter()
            .filter(|(key, _)| key.as_str() >= start && key.as_str() < end)
            .filter(|(_, values)| values.iter().any(|v| v.id.sequence <= through))
            .map(|(key, _)| (key.clone(), self.observe(key, select, through)))
            .collect()
    }
}

impl Request {
    pub fn check(&self) -> Result<(), Error> {
        if self.id == 0
            || self.points.len() + self.ranges.len() > 32
            || self.ranges.iter().any(|r| r.end <= r.start)
            || self.writes.len() > 4
            || self.writes.iter().any(|w| w.key.is_empty())
        {
            return Err(Error::Invalid);
        }
        let mut keys = std::collections::BTreeSet::new();
        if !self.writes.iter().all(|w| keys.insert(w.key.clone())) {
            return Err(Error::Invalid);
        }
        if self.unique.iter().any(|key| !keys.contains(key)) {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Machine {
    pub head: u64,
    pub policy: u64,
    pub branches: BTreeMap<u32, Branch>,
    pub outcomes: BTreeMap<u64, (Request, Decision)>,
}

impl Machine {
    pub fn view(&self, branch: u32, through: u64) -> View {
        View {
            branch,
            through,
            policy: self.policy,
        }
    }

    pub fn point_witness(&self, branch: u32, through: u64, key: &str, select: Select) -> PointRead {
        PointRead {
            key: key.into(),
            select,
            observed: self.observe(branch, key, select, through),
        }
    }

    pub fn range_witness(
        &self,
        branch: u32,
        through: u64,
        start: &str,
        end: &str,
        select: Select,
    ) -> RangeRead {
        RangeRead {
            start: start.into(),
            end: end.into(),
            select,
            observed: self
                .branches
                .get(&branch)
                .map_or_else(Vec::new, |b| b.range(start, end, select, through)),
        }
    }

    pub fn observe(&self, branch: u32, key: &str, select: Select, through: u64) -> Cell {
        self.branches
            .get(&branch)
            .map_or(Cell::Absent, |b| b.observe(key, select, through))
    }

    pub fn change_policy(&mut self, policy: u64) {
        self.head += 1;
        self.policy = policy;
    }

    pub fn record(
        &mut self,
        domain: u64,
        term: u64,
        requests: &[Request],
    ) -> Result<WindowRecord, Error> {
        let (parent, policy) = (self.head, self.policy);
        let entries = self.apply_window(requests)?;
        Ok(WindowRecord::finish(domain, term, parent, policy, entries))
    }

    pub fn apply_window(&mut self, requests: &[Request]) -> Result<Vec<Entry>, Error> {
        if requests.len() > 8 {
            return Err(Error::Limit);
        }
        let mut ids = std::collections::BTreeSet::new();
        if !requests.iter().all(|r| ids.insert(r.id)) {
            return Err(Error::Invalid);
        }
        let mut next = self.clone();
        let mut entries = Vec::with_capacity(requests.len());
        for request in requests {
            if let Some((original, decision)) = self.outcomes.get(&request.id) {
                if original != request {
                    return Err(Error::Mismatch);
                }
                entries.push(Entry {
                    request: request.clone(),
                    decision: *decision,
                    reused: true,
                });
                continue;
            }
            request.check()?;
            if request.base.through > self.head {
                return Err(Error::Stale);
            }
            let branch = request.base.branch;
            let sequence = next.head + 1;
            if request.base.policy != next.policy {
                let decision = Decision {
                    verdict: Verdict::Policy,
                    receipt: Receipt {
                        sequence,
                        events: 0,
                    },
                };
                entries.push(Entry {
                    request: request.clone(),
                    decision,
                    reused: false,
                });
                next.outcomes
                    .insert(request.id, (request.clone(), decision));
                next.head = sequence;
                continue;
            }
            let conflict = request
                .points
                .iter()
                .any(|p| next.observe(branch, &p.key, p.select, next.head) != p.observed)
                || request.ranges.iter().any(|r| {
                    next.branches
                        .get(&branch)
                        .map_or_else(Vec::new, |b| b.range(&r.start, &r.end, r.select, next.head))
                        != r.observed
                });
            let exists = request.unique.iter().any(|key| {
                next.branches
                    .get(&branch)
                    .is_some_and(|b| b.versions.contains_key(key))
            });
            let verdict = if conflict {
                Verdict::Conflict
            } else if exists {
                Verdict::Exists
            } else if request.writes.is_empty() {
                Verdict::ReadOnly
            } else {
                Verdict::Committed
            };
            let events = if verdict == Verdict::Committed {
                request.writes.len() as u16
            } else {
                0
            };
            let decision = Decision {
                verdict,
                receipt: Receipt { sequence, events },
            };
            if verdict == Verdict::Committed {
                let state = next.branches.entry(branch).or_default();
                for (ordinal, write) in request.writes.iter().enumerate() {
                    state
                        .versions
                        .entry(write.key.clone())
                        .or_default()
                        .push(Stored {
                            id: VersionId {
                                sequence,
                                ordinal: ordinal as u16,
                            },
                            time: write.time,
                            edit: write.edit.clone(),
                        });
                }
            }
            entries.push(Entry {
                request: request.clone(),
                decision,
                reused: false,
            });
            next.outcomes
                .insert(request.id, (request.clone(), decision));
            next.head = sequence;
        }
        *self = next;
        Ok(entries)
    }

    pub fn apply_record(&mut self, record: &WindowRecord) -> Result<(), Error> {
        if record.parent != self.head || record.policy != self.policy {
            return Err(Error::Stale);
        }
        let mut next = self.clone();
        for entry in &record.entries {
            if entry.reused {
                if next.outcomes.get(&entry.request.id)
                    != Some(&(entry.request.clone(), entry.decision))
                {
                    return Err(Error::Mismatch);
                }
                continue;
            }
            if entry.decision.receipt.sequence != next.head + 1 {
                return Err(Error::Stale);
            }
            match entry.decision.verdict {
                Verdict::Committed => {
                    if entry.decision.receipt.events as usize != entry.request.writes.len() {
                        return Err(Error::Invalid);
                    }
                    let branch = entry.request.base.branch;
                    let state = next.branches.entry(branch).or_default();
                    for (ordinal, write) in entry.request.writes.iter().enumerate() {
                        state
                            .versions
                            .entry(write.key.clone())
                            .or_default()
                            .push(Stored {
                                id: VersionId {
                                    sequence: entry.decision.receipt.sequence,
                                    ordinal: ordinal as u16,
                                },
                                time: write.time,
                                edit: write.edit.clone(),
                            });
                    }
                }
                Verdict::ReadOnly | Verdict::Conflict | Verdict::Exists | Verdict::Policy => {
                    if entry.decision.receipt.events != 0 {
                        return Err(Error::Invalid);
                    }
                }
            }
            next.head = entry.decision.receipt.sequence;
            next.outcomes
                .insert(entry.request.id, (entry.request.clone(), entry.decision));
        }
        *self = next;
        Ok(())
    }
}
