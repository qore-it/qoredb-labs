//! Visible-corpus ranking oracle for D071 native search probes.
use super::*;
use qoredb_goals::canonical::sha256_hex;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn tokenize(text: &str) -> Vec<String> {
    text.split_ascii_whitespace()
        .map(str::to_ascii_lowercase)
        .collect()
}

pub(super) fn query_terms(text: &str) -> Result<BTreeSet<String>> {
    require(text.len() <= 4096, "native query too long")?;
    let terms: BTreeSet<String> = tokenize(text).into_iter().collect();
    require(!terms.is_empty(), "empty native query terms")?;
    Ok(terms)
}

#[derive(Clone, Debug)]
pub(super) struct Hit {
    pub doc: Doc,
    pub numerator: u64,
    pub denominator: u64,
}

pub(super) fn tuple(hit: &Hit) -> Value {
    json!([
        hit.doc.key,
        hit.doc.transaction,
        hit.doc.ordinal,
        hit.numerator,
        hit.denominator,
        sha256_hex(hit.doc.text.as_bytes())
    ])
}

pub(super) struct Corpus {
    docs: Vec<Doc>,
    n: u64,
    length: u64,
    freqs: Vec<BTreeMap<String, u64>>,
    doc_lengths: Vec<u64>,
    postings: BTreeMap<String, Vec<usize>>,
}

impl Corpus {
    pub(super) fn new(docs: Vec<Doc>) -> Result<Self> {
        let n = docs.len() as u64;
        let mut length = 0u64;
        let mut freqs = Vec::with_capacity(docs.len());
        let mut doc_lengths = Vec::with_capacity(docs.len());
        let mut postings: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (index, doc) in docs.iter().enumerate() {
            let tokens = tokenize(&doc.text);
            let doc_length = u64::try_from(tokens.len())
                .map_err(|_| bad("native document token count overflow"))?;
            length = length
                .checked_add(doc_length)
                .ok_or_else(|| bad("native corpus length overflow"))?;
            let mut counts: BTreeMap<String, u64> = BTreeMap::new();
            for token in tokens {
                *counts.entry(token).or_insert(0) += 1;
            }
            for term in counts.keys() {
                postings.entry(term.clone()).or_default().push(index);
            }
            freqs.push(counts);
            doc_lengths.push(doc_length);
        }
        Ok(Self {
            docs,
            n,
            length,
            freqs,
            doc_lengths,
            postings,
        })
    }

    pub(super) fn terms(&self) -> BTreeSet<String> {
        self.postings.keys().cloned().collect()
    }

    pub(super) fn search_terms(&self, terms: &BTreeSet<String>) -> Result<Vec<Hit>> {
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let mut lists = Vec::with_capacity(terms.len());
        for term in terms {
            match self.postings.get(term) {
                Some(list) => lists.push(list),
                None => return Ok(Vec::new()),
            }
        }
        lists.sort_by_key(|list| list.len());
        let mut hits = Vec::new();
        for &index in lists[0] {
            let counts = &self.freqs[index];
            let mut frequency = 0u64;
            let mut found = true;
            for term in terms {
                match counts.get(term) {
                    Some(&count) => {
                        frequency = frequency
                            .checked_add(count)
                            .ok_or_else(|| bad("native term frequency overflow"))?;
                    }
                    None => {
                        found = false;
                        break;
                    }
                }
            }
            if !found {
                continue;
            }
            let doc = &self.docs[index];
            let doc_length = self.doc_lengths[index];
            let numerator = 4u64
                .checked_mul(frequency)
                .and_then(|value| value.checked_mul(self.length))
                .ok_or_else(|| bad("native rank numerator overflow"))?;
            let extra = 3u64
                .checked_mul(doc_length)
                .and_then(|value| value.checked_mul(self.n))
                .ok_or_else(|| bad("native rank denominator overflow"))?;
            let denominator = numerator
                .checked_add(self.length)
                .and_then(|value| value.checked_add(extra))
                .ok_or_else(|| bad("native rank denominator overflow"))?;
            require(
                numerator > 0 && denominator > numerator,
                "non-positive native rank score",
            )?;
            if !(START..END).contains(&doc.key) {
                continue;
            }
            hits.push(Hit {
                doc: doc.clone(),
                numerator,
                denominator,
            });
        }
        hits.sort_by(|left, right| {
            (u128::from(right.numerator) * u128::from(left.denominator))
                .cmp(&(u128::from(left.numerator) * u128::from(right.denominator)))
                .then_with(|| {
                    (left.doc.key, left.doc.transaction, left.doc.ordinal).cmp(&(
                        right.doc.key,
                        right.doc.transaction,
                        right.doc.ordinal,
                    ))
                })
        });
        hits.truncate(LIMIT);
        Ok(hits)
    }
}

pub(super) fn latest_docs(docs: &[Doc], through: u64) -> Result<Vec<Doc>> {
    let mut latest: BTreeMap<u8, Doc> = BTreeMap::new();
    for doc in docs {
        if doc.transaction > through {
            continue;
        }
        match latest.get(&doc.key) {
            None => {
                latest.insert(doc.key, doc.clone());
            }
            Some(old) => {
                let old_id = (old.transaction, old.ordinal);
                let new_id = (doc.transaction, doc.ordinal);
                require(new_id != old_id, "duplicate rank version")?;
                if new_id > old_id {
                    latest.insert(doc.key, doc.clone());
                }
            }
        }
    }
    Ok(latest.into_values().collect())
}
