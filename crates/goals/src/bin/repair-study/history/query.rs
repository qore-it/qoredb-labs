//! Point, temporal-range, ranked-search and feed reads over persisted state.
use qoredb_goals::canonical::sha256_hex;
use std::collections::{BTreeMap, BTreeSet};

use super::model::{
    FeedEvent, FeedTxn, Intent, Occurrence, Point, PointHit, Policy, PositionRecord, RangeRow,
    Ranked, Receipt, State, StoredReceipt, Verdict, Version, feed_root, masked, terms_of,
};

impl State {
    pub fn check_epoch(&self, epoch: u32) -> Result<(), String> {
        if epoch != self.policy.epoch {
            return Err(format!(
                "stale-policy: request epoch {epoch}, current {}",
                self.policy.epoch
            ));
        }
        Ok(())
    }

    pub fn apply(&mut self, intent: &Intent) -> Result<Receipt, String> {
        self.attempts += 1;
        if let Some(stored) = self.receipts.get(&intent.id) {
            if stored.intent != *intent {
                return Err(format!("intent-mismatch: id {}", intent.id));
            }
            return Ok(stored.receipt.clone());
        }
        let position = self.through + 1;
        let conflict = intent
            .empty
            .is_some_and(|(lo, hi)| self.versions.range(lo..hi).next().is_some());
        let withdrawn = intent.puts.iter().any(|p| self.policy.refuses_key(p.key));
        let verdict = if intent.withdraw.is_some() {
            Verdict::Policy
        } else if conflict {
            Verdict::Conflict
        } else if withdrawn {
            Verdict::Withdrawn
        } else if intent.puts.is_empty() {
            Verdict::ReadOnly
        } else {
            Verdict::Committed
        };
        self.through = position;
        let mut applied = vec![];
        let mut events = vec![];
        if verdict == Verdict::Committed {
            for put in &intent.puts {
                self.versions.entry(put.key).or_default().push(Version {
                    position,
                    time: put.time,
                    value: put.value,
                });
                for term in terms_of(&put.text) {
                    self.postings.entry(term).or_default().push(Occurrence {
                        position,
                        key: put.key,
                    });
                }
                events.push(FeedEvent::Value {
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
            events.push(FeedEvent::Policy {
                keys: withdraw.keys.clone(),
                terms: withdraw.terms.clone(),
            });
        }
        let events_count = events.len() as u32;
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
            events: events_count,
        };
        self.receipts.insert(
            intent.id,
            StoredReceipt {
                intent: intent.clone(),
                receipt: receipt.clone(),
            },
        );
        Ok(receipt)
    }

    pub fn prefix(&self, pin: u32) -> Result<Self, String> {
        if pin > self.through {
            return Err(format!("pin {pin} beyond through {}", self.through));
        }
        let mut versions = BTreeMap::new();
        for (key, rows) in &self.versions {
            let kept: Vec<_> = rows.iter().filter(|r| r.position <= pin).cloned().collect();
            if !kept.is_empty() {
                versions.insert(*key, kept);
            }
        }
        let mut postings = BTreeMap::new();
        for (term, rows) in &self.postings {
            let kept: Vec<_> = rows.iter().filter(|r| r.position <= pin).cloned().collect();
            if !kept.is_empty() {
                postings.insert(term.clone(), kept);
            }
        }
        let receipts = self
            .receipts
            .iter()
            .filter(|(_, s)| s.receipt.position <= pin)
            .map(|(id, s)| (*id, s.clone()))
            .collect();
        let mut out = Self {
            through: pin,
            attempts: 0,
            positions: self
                .positions
                .iter()
                .filter(|r| r.position <= pin)
                .cloned()
                .collect(),
            receipts,
            versions,
            postings,
            feed: self
                .feed
                .iter()
                .filter(|t| t.position <= pin)
                .cloned()
                .collect(),
            policy: Policy::as_of(&self.positions, pin),
            feed_cursor: self.feed_cursor.min(pin),
            feed_digest: feed_root(),
        };
        out.attempts = out.positions.len() as u32;
        Ok(out)
    }

    /// Current disclosure applies even to a child pinned at an older cut.
    pub fn child(&self, pin: u32, private: &[Intent]) -> Result<Self, String> {
        let mut child = self.prefix(pin)?;
        child.policy = self.policy.clone();
        for intent in private {
            child.apply(intent)?;
        }
        Ok(child)
    }

    pub fn point(&self, epoch: u32, cut: u32, key: u16) -> Result<Point, String> {
        self.check_epoch(epoch)?;
        if cut > self.through {
            return Err(format!("future-cut: {cut} beyond {}", self.through));
        }
        if self.policy.refuses_key(key) {
            return Ok(Point::Withdrawn);
        }
        let hit = self
            .versions
            .get(&key)
            .into_iter()
            .flatten()
            .filter(|v| v.position <= cut)
            .max_by_key(|v| (v.time, v.position));
        Ok(match hit {
            Some(v) => Point::Value(PointHit {
                position: v.position,
                time: v.time,
                value: v.value,
            }),
            None => Point::Absent,
        })
    }

    pub fn range(
        &self,
        epoch: u32,
        cut: u32,
        keys: (u16, u16),
        times: (i64, i64),
    ) -> Result<Vec<RangeRow>, String> {
        self.check_epoch(epoch)?;
        if cut > self.through {
            return Err(format!("future-cut: {cut} beyond {}", self.through));
        }
        let mut out = vec![];
        for (key, rows) in self.versions.range(keys.0..keys.1) {
            if self.policy.refuses_key(*key) {
                continue;
            }
            for v in rows {
                if v.position <= cut && times.0 <= v.time && v.time < times.1 {
                    out.push(RangeRow {
                        key: *key,
                        position: v.position,
                        time: v.time,
                        value: v.value,
                    });
                }
            }
        }
        out.sort_by_key(|r| (r.key, r.position));
        Ok(out)
    }

    pub fn search(
        &self,
        epoch: u32,
        cut: u32,
        terms: &[&str],
        limit: usize,
    ) -> Result<Vec<Ranked>, String> {
        self.check_epoch(epoch)?;
        if cut > self.through {
            return Err(format!("future-cut: {cut} beyond {}", self.through));
        }
        for term in terms {
            if self.policy.refuses_term(term) {
                return Err(format!("term-withdrawn: {term}"));
            }
        }
        let mut agg: BTreeMap<u16, (BTreeSet<String>, u32, u32)> = BTreeMap::new();
        for term in terms {
            for occ in self.postings.get(*term).into_iter().flatten() {
                if occ.position <= cut && !self.policy.refuses_key(occ.key) {
                    let row = agg.entry(occ.key).or_default();
                    row.0.insert((*term).to_string());
                    row.1 += 1;
                    row.2 = row.2.max(occ.position);
                }
            }
        }
        let mut ranked: Vec<Ranked> = agg
            .into_iter()
            .map(|(key, (matched, occurrences, latest))| Ranked {
                key,
                matched: matched.len() as u32,
                occurrences,
                latest,
            })
            .collect();
        ranked.sort_by(|a, b| {
            b.matched
                .cmp(&a.matched)
                .then(b.occurrences.cmp(&a.occurrences))
                .then(b.latest.cmp(&a.latest))
                .then(a.key.cmp(&b.key))
        });
        ranked.truncate(limit);
        Ok(ranked)
    }

    pub fn drain(&mut self, target: u32) -> Result<Vec<FeedTxn>, String> {
        if target < self.feed_cursor || target > self.through {
            return Err(format!("feed target {target} beyond {}", self.through));
        }
        let start = self.feed_cursor;
        let mut out = vec![];
        for txn in self
            .feed
            .iter()
            .filter(|t| start < t.position && t.position <= target)
        {
            out.push(masked(txn, &self.policy));
            let raw = serde_json::to_string(txn).expect("feed serializes");
            self.feed_digest = sha256_hex(format!("{}|{}", self.feed_digest, raw).as_bytes());
        }
        self.feed_cursor = target;
        Ok(out)
    }
}
