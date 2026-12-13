//! Independent replay of the encoded cold history, used only for checks.
use qoredb_goals::canonical::sha256_hex;
use std::collections::{BTreeMap, BTreeSet};

use super::model::{
    FeedEvent, FeedTxn, Intent, Occurrence, Point, PointHit, Policy, PositionRecord, RangeRow,
    Ranked, Receipt, Verdict, commitment_of, feed_root,
};

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub through: u32,
    pub attempts: u32,
    pub positions: Vec<PositionRecord>,
    pub receipts: BTreeMap<u64, (Intent, Receipt)>,
    pub postings: BTreeMap<String, Vec<Occurrence>>,
    pub feed: Vec<FeedTxn>,
    pub policy: Policy,
    added: BTreeMap<String, Vec<u32>>,
}

impl Snapshot {
    pub fn empty() -> Self {
        Self {
            through: 0,
            attempts: 0,
            positions: vec![],
            receipts: BTreeMap::new(),
            postings: BTreeMap::new(),
            feed: vec![],
            policy: Policy::default(),
            added: BTreeMap::new(),
        }
    }

    pub fn commitment(&self) -> String {
        commitment_of(self.through, &self.positions, &self.policy)
    }

    pub fn apply_action(&mut self, intents: &[Intent]) -> Result<(), String> {
        self.added.clear();
        for intent in intents {
            self.apply(intent)?;
        }
        Ok(())
    }

    pub fn apply(&mut self, intent: &Intent) -> Result<Receipt, String> {
        self.attempts += 1;
        if let Some((prior, receipt)) = self.receipts.get(&intent.id) {
            if prior != intent {
                return Err(format!("oracle-intent-mismatch: id {}", intent.id));
            }
            return Ok(receipt.clone());
        }
        let position = self.through + 1;
        let conflict = intent.empty.is_some_and(|(lo, hi)| {
            self.positions
                .iter()
                .flat_map(|r| &r.puts)
                .any(|p| (lo..hi).contains(&p.key))
        });
        let withdrawn = intent
            .puts
            .iter()
            .any(|p| self.policy.withdrawn_keys.contains(&p.key));
        let verdict = match (
            &intent.withdraw,
            conflict,
            withdrawn,
            intent.puts.is_empty(),
        ) {
            (Some(_), _, _, _) => Verdict::Policy,
            (None, true, _, _) => Verdict::Conflict,
            (None, false, true, _) => Verdict::Withdrawn,
            (None, false, false, true) => Verdict::ReadOnly,
            _ => Verdict::Committed,
        };
        self.through = position;
        let mut applied = vec![];
        let mut events = vec![];
        if verdict == Verdict::Committed {
            for put in &intent.puts {
                for term in put
                    .text
                    .split_ascii_whitespace()
                    .map(str::to_ascii_lowercase)
                {
                    self.postings
                        .entry(term.clone())
                        .or_default()
                        .push(Occurrence {
                            position,
                            key: put.key,
                        });
                    self.added.entry(term).or_default().push(position);
                }
                events.push(super::model::FeedEvent::Value {
                    key: put.key,
                    time: put.time,
                    value: put.value,
                });
                applied.push(put.clone());
            }
        }
        if let Some(withdraw) = &intent.withdraw {
            self.policy.epoch += 1;
            self.policy.at = position;
            self.policy
                .withdrawn_keys
                .extend(withdraw.keys.iter().copied());
            self.policy
                .withdrawn_terms
                .extend(withdraw.terms.iter().cloned());
            events.push(super::model::FeedEvent::Policy {
                keys: withdraw.keys.clone(),
                terms: withdraw.terms.clone(),
            });
        }
        let count = events.len() as u32;
        self.positions.push(PositionRecord {
            position,
            id: intent.id,
            at: intent.at,
            verdict,
            puts: applied,
            empty: intent.empty,
            withdraw: intent.withdraw.clone(),
        });
        self.feed.push(FeedTxn {
            position,
            id: intent.id,
            verdict,
            events,
        });
        let receipt = Receipt {
            position,
            id: intent.id,
            verdict,
            events: count,
        };
        self.receipts
            .insert(intent.id, (intent.clone(), receipt.clone()));
        Ok(receipt)
    }

    /// Postings added by the most recent `apply_action`.
    pub fn take_postings(&mut self) -> Vec<super::extent::PostingRow> {
        let added = std::mem::take(&mut self.added);
        added
            .into_iter()
            .map(|(term, mut positions)| {
                positions.sort_unstable();
                super::extent::PostingRow { term, positions }
            })
            .collect()
    }

    pub fn posting_rows(&self) -> Vec<super::extent::PostingRow> {
        self.postings
            .iter()
            .map(|(term, rows)| {
                let mut positions: Vec<u32> = rows.iter().map(|r| r.position).collect();
                positions.sort_unstable();
                positions.dedup();
                super::extent::PostingRow {
                    term: term.clone(),
                    positions,
                }
            })
            .collect()
    }

    pub fn point(&self, epoch: u32, cut: u32, key: u16) -> Result<Point, String> {
        if epoch != self.policy.epoch {
            return Err(format!("stale-policy: request epoch {epoch}"));
        }
        if cut > self.through {
            return Err(format!("future-cut: {cut} beyond {}", self.through));
        }
        if self.policy.withdrawn_keys.contains(&key) {
            return Ok(Point::Withdrawn);
        }
        let mut hit = None;
        for r in self.positions.iter().take(cut as usize) {
            for v in &r.puts {
                if v.key == key && hit.as_ref().is_none_or(|h: &PointHit| h.time <= v.time) {
                    hit = Some(PointHit {
                        position: r.position,
                        time: v.time,
                        value: v.value,
                    });
                }
            }
        }
        Ok(hit.map_or(Point::Absent, Point::Value))
    }

    pub fn range(
        &self,
        epoch: u32,
        cut: u32,
        keys: (u16, u16),
        times: (i64, i64),
    ) -> Result<Vec<RangeRow>, String> {
        if epoch != self.policy.epoch {
            return Err(format!("stale-policy: request epoch {epoch}"));
        }
        if cut > self.through {
            return Err(format!("future-cut: {cut} beyond {}", self.through));
        }
        let mut rows = vec![];
        for r in self.positions.iter().take(cut as usize) {
            for v in &r.puts {
                if (keys.0..keys.1).contains(&v.key)
                    && !self.policy.refuses_key(v.key)
                    && (times.0..times.1).contains(&v.time)
                {
                    rows.push(RangeRow {
                        key: v.key,
                        position: r.position,
                        time: v.time,
                        value: v.value,
                    });
                }
            }
        }
        rows.sort_by_key(|r| (r.key, r.position));
        Ok(rows)
    }

    pub fn search(
        &self,
        epoch: u32,
        cut: u32,
        terms: &[&str],
        limit: usize,
    ) -> Result<Vec<Ranked>, String> {
        if epoch != self.policy.epoch {
            return Err(format!("stale-policy: request epoch {epoch}"));
        }
        if cut > self.through {
            return Err(format!("future-cut: {cut} beyond {}", self.through));
        }
        for term in terms {
            if self.policy.withdrawn_terms.contains(*term) {
                return Err(format!("term-withdrawn: {term}"));
            }
        }
        let mut agg: BTreeMap<u16, (BTreeSet<String>, u32, u32)> = BTreeMap::new();
        for record in self.positions.iter().take(cut as usize) {
            for p in &record.puts {
                if self.policy.refuses_key(p.key) {
                    continue;
                }
                for term in p.text.split_ascii_whitespace().map(str::to_ascii_lowercase) {
                    if terms.contains(&term.as_str()) {
                        let row = agg.entry(p.key).or_default();
                        row.0.insert(term);
                        row.1 += 1;
                        row.2 = record.position;
                    }
                }
            }
        }
        let mut out: Vec<Ranked> = agg
            .into_iter()
            .map(|(key, (set, occurrences, latest))| Ranked {
                key,
                matched: set.len() as u32,
                occurrences,
                latest,
            })
            .collect();
        out.sort_by_key(|r| (!r.matched, !r.occurrences, !r.latest, r.key));
        out.truncate(limit);
        Ok(out)
    }

    pub fn feed_slice(&self, cursor: u32, target: u32) -> Vec<FeedTxn> {
        self.positions[cursor as usize..target as usize]
            .iter()
            .map(|r| {
                let mut events = vec![];
                for p in &r.puts {
                    events.push(if self.policy.withdrawn_keys.contains(&p.key) {
                        FeedEvent::Erased { key: p.key }
                    } else {
                        FeedEvent::Value {
                            key: p.key,
                            time: p.time,
                            value: p.value,
                        }
                    });
                }
                if let Some(w) = &r.withdraw {
                    events.push(FeedEvent::Policy {
                        keys: w.keys.clone(),
                        terms: w.terms.clone(),
                    });
                }
                FeedTxn {
                    position: r.position,
                    id: r.id,
                    verdict: r.verdict,
                    events,
                }
            })
            .collect()
    }

    pub fn feed_digest_through(&self, target: u32) -> String {
        let mut digest = feed_root();
        for txn in self.feed.iter().filter(|t| t.position <= target) {
            let raw = serde_json::to_string(txn).expect("feed serializes");
            digest = sha256_hex(format!("{digest}|{raw}").as_bytes());
        }
        digest
    }

    pub fn prefix(&self, pin: u32) -> Result<Self, String> {
        if pin > self.through {
            return Err(format!("pin {pin} beyond {}", self.through));
        }
        let mut out = Self::empty();
        out.through = pin;
        out.positions = self
            .positions
            .iter()
            .filter(|r| r.position <= pin)
            .cloned()
            .collect();
        out.attempts = out.positions.len() as u32;
        out.receipts = self
            .receipts
            .iter()
            .filter(|(_, (_, r))| r.position <= pin)
            .map(|(id, row)| (*id, row.clone()))
            .collect();
        for (term, rows) in &self.postings {
            let kept: Vec<_> = rows.iter().filter(|r| r.position <= pin).cloned().collect();
            if !kept.is_empty() {
                out.postings.insert(term.clone(), kept);
            }
        }
        out.feed = self
            .feed
            .iter()
            .filter(|t| t.position <= pin)
            .cloned()
            .collect();
        out.policy = Policy::as_of(&self.positions, pin);
        Ok(out)
    }

    pub fn child(&self, pin: u32, private: &[Intent]) -> Result<Self, String> {
        let mut child = self.prefix(pin)?;
        child.policy = self.policy.clone();
        for intent in private {
            child.apply(intent)?;
        }
        Ok(child)
    }
}
