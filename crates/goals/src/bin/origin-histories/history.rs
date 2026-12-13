//! One immutable candidate, including private positions that must never leak.
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Put {
    pub key: u8,
    pub time: i32,
    pub value: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Intent {
    pub id: u32,
    pub at: u32,
    pub actor: u8,
    pub empty: Option<(u8, u8)>,
    pub puts: Vec<Put>,
    pub erase: Option<u8>,
}

impl Intent {
    pub fn new(id: u32, key: u8, time: i32, value: i32) -> Self {
        Self {
            id,
            at: 0,
            actor: 0,
            empty: None,
            puts: vec![Put { key, time, value }],
            erase: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Verdict {
    Commit,
    Conflict,
    ReadOnly,
    Policy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Receipt {
    pub position: u32,
    pub id: u32,
    pub verdict: Verdict,
    pub events: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Payload {
    Value(Put),
    Erased,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Transaction {
    pub position: u32,
    pub id: u32,
    pub events: Vec<Payload>,
}

#[derive(Clone, Debug, Default)]
pub struct Root {
    pub through: u32,
    pub policy: u32,
    versions: BTreeMap<u8, Vec<(u32, Put)>>,
    receipts: BTreeMap<u32, (Intent, Receipt)>,
    stream: Vec<Transaction>,
    erased: Option<u8>,
    branch: Option<u32>,
}

impl Root {
    pub fn retry(&self, request: &Intent) -> Result<Option<Receipt>, &'static str> {
        match self.receipts.get(&request.id) {
            Some((prior, r)) if request == prior => Ok(Some(*r)),
            Some(_) => Err("mismatch"),
            None => Ok(None),
        }
    }

    pub fn apply(&mut self, intent: &Intent) -> Result<Receipt, &'static str> {
        if intent.actor != u8::from(self.branch.is_some()) {
            return Err("denied");
        }
        if let Some(saved) = self.retry(intent)? {
            return Ok(saved);
        }
        if intent.at > self.through {
            return Err("future");
        }
        let conflict = intent
            .empty
            .is_some_and(|(lo, hi)| self.versions.range(lo..hi).next().is_some());
        let verdict =
            if intent.at < self.policy || intent.puts.iter().any(|p| Some(p.key) == self.erased) {
                Verdict::Policy
            } else if conflict {
                Verdict::Conflict
            } else if intent.puts.is_empty() && intent.erase.is_none() {
                Verdict::ReadOnly
            } else {
                Verdict::Commit
            };
        self.through += 1;
        let position = self.through;
        let mut events = vec![];
        if verdict == Verdict::Commit {
            for &put in &intent.puts {
                self.versions
                    .entry(put.key)
                    .or_default()
                    .push((position, put));
                events.push(Payload::Value(put));
            }
            if let Some(key) = intent.erase {
                self.erased = Some(key);
                self.policy = position;
            }
        }
        let receipt = Receipt {
            position,
            id: intent.id,
            verdict,
            events: events.len(),
        };
        if !events.is_empty() {
            self.stream.push(Transaction {
                position,
                id: intent.id,
                events,
            });
        }
        self.receipts.insert(intent.id, (intent.clone(), receipt));
        Ok(receipt)
    }

    pub fn point(
        &self,
        actor: u8,
        at: u32,
        policy: u32,
        key: u8,
        effective: Option<i32>,
    ) -> Result<Option<Payload>, &'static str> {
        if actor != u8::from(self.branch.is_some()) {
            return Err("denied");
        }
        if policy != self.policy || at > self.through {
            return Err("stale");
        }
        if self.erased == Some(key) {
            return Ok(Some(Payload::Erased));
        }
        let hit = self
            .versions
            .get(&key)
            .into_iter()
            .flatten()
            .filter(|(n, p)| *n <= at && effective.is_none_or(|t| p.time <= t))
            .max_by_key(|(n, p)| (effective.map(|_| p.time), *n));
        Ok(hit.map(|(_, p)| Payload::Value(*p)))
    }

    pub fn feed(&self, after: u32) -> Vec<Transaction> {
        let mut delivered = vec![];
        for row in self.stream.iter().filter(|r| r.position > after) {
            let mut tx = row.clone();
            for event in &mut tx.events {
                if matches!(event,Payload::Value(p) if Some(p.key)==self.erased) {
                    *event = Payload::Erased;
                }
            }
            delivered.push(tx);
        }
        delivered
    }

    pub fn fork(&self, pin: &Root) -> Result<Self, &'static str> {
        if pin.through > self.through
            || pin.branch.is_some()
            || pin
                .receipts
                .iter()
                .any(|(id, r)| self.receipts.get(id) != Some(r))
        {
            return Err("foreign");
        }
        let mut child = pin.clone();
        child.branch = Some(pin.through);
        child.policy = self.policy;
        child.erased = self.erased;
        child.through = self.through + 1;
        Ok(child)
    }
}

pub fn intents() -> Vec<Intent> {
    let mut items = Vec::new();
    for n in 1..=48 {
        // All observations precede the publication wave.
        let mut r = Intent::new(100 + n, 20 + (n % 7) as u8, n as i32, n as i32);
        match n {
            1 => {
                r = Intent::new(101, 1, 30, 1);
                r.puts.push(Put {
                    key: 129,
                    time: 30,
                    value: 2,
                });
            }
            2 | 3 => {
                r.puts[0].key = (n + 8) as u8;
                r.empty = Some((10, 12));
            }
            4 => {
                r.puts.clear();
                r.empty = Some((5, 6));
            }
            5 => r = Intent::new(105, 1, 30, 5),
            6 => r = Intent::new(106, 1, 5, 6),
            7 => r = Intent::new(107, 7, 1, 7),
            48 => {
                r.puts.clear();
                r.erase = Some(7);
            }
            _ => {}
        }
        items.push(r);
    }
    items
}
