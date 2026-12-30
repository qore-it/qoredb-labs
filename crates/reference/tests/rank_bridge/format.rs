use qoredb::{SearchHit, SearchScore, SearchSelector, Selector, VersionId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Corpus {
    pub documents: u64,
    pub tokens: u64,
}

impl Corpus {
    pub fn add(self, other: Self) -> Option<Self> {
        Some(Self {
            documents: self.documents.checked_add(other.documents)?,
            tokens: self.tokens.checked_add(other.tokens)?,
        })
    }

    pub fn sub(self, other: Self) -> Option<Self> {
        Some(Self {
            documents: self.documents.checked_sub(other.documents)?,
            tokens: self.tokens.checked_sub(other.tokens)?,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Refusal {
    Gap(&'static str),
    StaleSuffix {
        requested: u64,
        covered: u64,
    },
    WrongBoundary {
        prefix_through: u64,
        suffix_start: u64,
    },
    NonGenesisPrefix {
        start: u64,
    },
    WrongStore,
    Limit,
    InvalidCursor,
    Invalid(&'static str),
    Io(String),
}

pub type Result<T> = std::result::Result<T, Refusal>;

impl From<std::io::Error> for Refusal {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Stats {
    pub postings: u64,
    pub chains: u64,
    pub docs: u64,
    pub files_read: u64,
    pub files_probed: u64,
    pub bytes_read: u64,
}

impl Stats {
    pub fn examined(&self) -> u64 {
        self.postings + self.chains + self.docs
    }

    pub fn probe(&mut self) {
        self.files_probed += 1;
    }

    pub fn read(&mut self, bytes: usize) {
        self.files_read += 1;
        self.bytes_read += bytes as u64;
    }

    fn charge(&mut self, limit: u64, field: u8) -> Result<()> {
        if self.examined() >= limit {
            return Err(Refusal::Limit);
        }
        match field {
            0 => self.postings += 1,
            1 => self.chains += 1,
            _ => self.docs += 1,
        }
        Ok(())
    }

    pub fn posting(&mut self, limit: u64) -> Result<()> {
        self.charge(limit, 0)
    }

    pub fn chain(&mut self, limit: u64) -> Result<()> {
        self.charge(limit, 1)
    }

    pub fn document(&mut self, limit: u64) -> Result<()> {
        self.charge(limit, 2)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Meta {
    pub store_id: String,
    pub start: u64,
    pub through: u64,
    pub transactions: u64,
    pub events: u64,
    pub postings: u64,
    pub entities: u64,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, Eq, PartialEq)]
pub struct TotalsEntry {
    pub through: u64,
    pub latest: Corpus,
    pub all: Corpus,
    pub removed_latest: Corpus,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Totals {
    pub entries: Vec<TotalsEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PostingRow {
    pub id: VersionId,
    pub entity: String,
    pub length: u64,
    pub frequency: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Chain {
    pub entity: String,
    pub ids: Vec<VersionId>,
}

#[derive(Clone, Debug, Default)]
pub struct BuildStats {
    pub transactions: u64,
    pub events: u64,
    pub postings: u64,
    pub entities: u64,
    pub docs: u64,
    pub files: u64,
    pub bytes_written: u64,
    pub read_files: u64,
    pub read_bytes: u64,
    pub probes: u64,
    pub invalidations: u64,
    pub removed_documents: u64,
    pub removed_tokens: u64,
    pub manifest_entries: u64,
    pub manifest_files: u64,
    pub manifest_bytes: u64,
    pub manifest_hash_bytes: u64,
}

pub fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
}

pub fn query_terms(text: &str) -> Result<Vec<String>> {
    if text.len() > 4096 {
        return Err(Refusal::Invalid("query exceeds 4096 bytes"));
    }
    let terms: BTreeSet<_> = words(text).collect();
    if !(1..=16).contains(&terms.len()) {
        return Err(Refusal::Invalid("search requires 1..=16 distinct terms"));
    }
    Ok(terms.into_iter().collect())
}

pub fn measure(payload: &str, terms: &[String]) -> (u64, u64) {
    let mut length = 0;
    let mut frequency = 0;
    let mut seen = vec![false; terms.len()];
    for word in words(payload) {
        length += 1;
        if let Ok(i) = terms.binary_search(&word) {
            seen[i] = true;
            frequency += 1;
        }
    }
    if !seen.iter().all(|&found| found) {
        frequency = 0;
    }
    (length, frequency)
}

pub fn score(length: u64, frequency: u64, documents: u64, tokens: u64) -> Result<SearchScore> {
    if documents == 0 || tokens < length || frequency == 0 {
        return Err(Refusal::Gap("invalid score inputs"));
    }
    let num = 4 * u128::from(frequency) * u128::from(tokens);
    let den = num + u128::from(tokens) + 3 * u128::from(length) * u128::from(documents);
    let narrow = |n: u128| u64::try_from(n).map_err(|_| Refusal::Invalid("score overflow"));
    Ok(SearchScore {
        numerator: narrow(num)?,
        denominator: narrow(den)?,
    })
}

pub fn selector_label(selector: SearchSelector) -> String {
    match selector {
        SearchSelector::All => "all".into(),
        SearchSelector::One(selector) => match selector {
            Selector::Latest => "latest".into(),
            Selector::Oldest => "oldest".into(),
            Selector::EventTime(time) => format!("event-time:{time}"),
            Selector::Exact(id) => format!("exact:{}:{}", id.transaction, id.ordinal),
        },
    }
}

pub fn id_key(id: VersionId) -> (u64, u16) {
    (id.transaction, id.ordinal)
}

pub fn compare_hit_order(left: &SearchHit, right: &SearchHit) -> std::cmp::Ordering {
    let a = u128::from(left.score.numerator) * u128::from(right.score.denominator);
    let b = u128::from(right.score.numerator) * u128::from(left.score.denominator);
    b.cmp(&a)
        .then_with(|| left.version.entity.cmp(&right.version.entity))
        .then_with(|| id_key(left.version.id).cmp(&id_key(right.version.id)))
}
