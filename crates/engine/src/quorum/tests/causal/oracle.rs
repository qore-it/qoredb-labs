use super::*;
use crate::VersionId;
use branches::{Delivery, Document, Edit, Hit, Page, Query, Rule, Score, Select, Write};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn tokenize(text: &str) -> Vec<String> {
    text.split_ascii_whitespace()
        .map(str::to_ascii_lowercase)
        .collect()
}

#[derive(Clone, Default)]
pub(super) struct Oracle {
    pub(super) docs: BTreeMap<u8, Document>,
    hidden: BTreeSet<u8>,
    denied: BTreeSet<u8>,
    erased: BTreeSet<u8>,
    feed: Vec<Delivery>,
}

impl Oracle {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn apply(
        &mut self,
        branch: u32,
        position: u64,
        request: u64,
        writes: &[Write],
    ) -> Delivery {
        let mut changes = Vec::with_capacity(writes.len());
        for (ordinal, write) in writes.iter().enumerate() {
            let previous = self.docs.get(&write.key).map(|d| VersionId {
                transaction: d.id.transaction,
                ordinal: d.id.ordinal,
            });
            let doc = Document {
                key: write.key,
                id: VersionId {
                    transaction: position,
                    ordinal: ordinal as u16,
                },
                previous,
                time: write.time,
                edit: Edit::Put(write.edit.text().expect("text write").into()),
            };
            self.docs.insert(write.key, doc.clone());
            changes.push(doc);
        }
        let delivery = Delivery {
            branch,
            position,
            request,
            changes,
        };
        self.feed.push(delivery.clone());
        delivery
    }

    pub(super) fn apply_outcomes(
        &mut self,
        branch: u32,
        txs: &[Transaction],
        outcomes: &[Decision],
    ) {
        for (tx, d) in txs.iter().zip(outcomes) {
            if d.verdict == Verdict::Committed {
                self.apply(branch, d.receipt.sequence, tx.id(), &tx.input.writes);
            }
        }
    }

    pub(super) fn apply_policy(&mut self, rule: &Rule) {
        match *rule {
            Rule::Deny(k, true) => {
                self.denied.insert(k);
                self.hidden.insert(k);
            }
            Rule::Deny(k, false) => {
                self.denied.remove(&k);
                if !self.erased.contains(&k) {
                    self.hidden.remove(&k);
                }
            }
            Rule::Erase(k) => {
                self.erased.insert(k);
                self.hidden.insert(k);
            }
            Rule::Block(..) => panic!("unexpected rule"),
        }
    }

    fn redact(&self, doc: &Document) -> Document {
        let mut doc = doc.clone();
        if self.erased.contains(&doc.key) {
            doc.edit = Edit::Erased;
        } else if self.denied.contains(&doc.key) {
            doc.edit = Edit::Denied;
        }
        doc
    }

    pub(super) fn expected(&self, q: &Query) -> Vec<Hit> {
        let terms: BTreeSet<String> = q
            .text
            .as_deref()
            .map(tokenize)
            .unwrap_or_default()
            .into_iter()
            .collect();
        assert!(q.text.is_some() && !terms.is_empty());
        let mut n = 0u64;
        let mut length = 0u64;
        let mut candidates = Vec::new();
        for (key, doc) in &self.docs {
            if self.hidden.contains(key) {
                continue;
            }
            let tokens = tokenize(doc.edit.text().expect("oracle text doc"));
            let doc_len = tokens.len() as u64;
            n += 1;
            length += doc_len;
            let mut found = BTreeSet::new();
            let mut freq = 0u64;
            for token in &tokens {
                if terms.contains(token) {
                    found.insert(token.clone());
                    freq += 1;
                }
            }
            if found.len() == terms.len() && (q.start..q.end).contains(key) {
                candidates.push((*key, doc, doc_len, freq));
            }
        }
        let mut hits: Vec<Hit> = candidates
            .into_iter()
            .map(|(key, doc, doc_len, freq)| {
                let numerator = 4 * freq * length;
                let denominator = numerator + length + 3 * doc_len * n;
                Hit {
                    doc: Document {
                        key,
                        id: doc.id,
                        previous: doc.previous,
                        time: doc.time,
                        edit: doc.edit.clone(),
                    },
                    score: Some(Score {
                        numerator,
                        denominator,
                    }),
                }
            })
            .collect();
        hits.sort_by(|a, b| {
            let (x, y) = (a.score.as_ref().unwrap(), b.score.as_ref().unwrap());
            (u128::from(y.numerator) * u128::from(x.denominator))
                .cmp(&(u128::from(x.numerator) * u128::from(y.denominator)))
                .then_with(|| {
                    (a.doc.key, a.doc.id.transaction, a.doc.id.ordinal).cmp(&(
                        b.doc.key,
                        b.doc.id.transaction,
                        b.doc.id.ordinal,
                    ))
                })
        });
        hits
    }

    pub(super) fn assert_hits(&self, page: &Page<Hit>, q: &Query) {
        assert_eq!(page.query.as_ref(), Some(q), "page echoes query");
        assert!(page.next.is_none(), "full page has no continuation");
        assert_eq!(page.items, self.expected(q), "exact ranked hits");
    }

    pub(super) fn expected_point(&self, key: u8, select: Select) -> Option<Document> {
        let doc = self.docs.get(&key)?;
        match select {
            Select::Latest => Some(self.redact(doc)),
            Select::Effective(t) => (doc.time <= t).then(|| self.redact(doc)),
            _ => panic!("unsupported point select"),
        }
    }

    pub(super) fn expected_feed(&self, from: u64, to: u64) -> Vec<Delivery> {
        self.feed
            .iter()
            .filter(|d| d.position > from && d.position <= to)
            .map(|d| {
                let mut d = d.clone();
                for doc in &mut d.changes {
                    if self.erased.contains(&doc.key) {
                        doc.edit = Edit::Erased;
                    } else if self.denied.contains(&doc.key) {
                        doc.edit = Edit::Denied;
                    }
                }
                d
            })
            .collect()
    }
}
