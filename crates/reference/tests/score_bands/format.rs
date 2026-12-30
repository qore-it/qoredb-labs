use qoredb::{SearchScore, Version, VersionId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Corpus {
    pub documents: u64,
    pub tokens: u64,
}

impl Corpus {
    pub fn add(&mut self, length: u64) -> Result<()> {
        self.documents = self
            .documents
            .checked_add(1)
            .ok_or(Refusal::Gap("corpus overflow"))?;
        self.tokens = self
            .tokens
            .checked_add(length)
            .ok_or(Refusal::Gap("corpus overflow"))?;
        Ok(())
    }

    pub fn remove(&mut self, length: u64) -> Result<()> {
        self.documents = self
            .documents
            .checked_sub(1)
            .ok_or(Refusal::Gap("corpus underflow"))?;
        self.tokens = self
            .tokens
            .checked_sub(length)
            .ok_or(Refusal::Gap("corpus underflow"))?;
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Refusal {
    Gap(&'static str),
    Coverage { requested: u64, covered: u64 },
    Limit,
    InvalidCursor,
    WrongStore,
    Unsupported(&'static str),
    Invalid(&'static str),
    Io(String),
}

pub type Result<T> = std::result::Result<T, Refusal>;

impl From<std::io::Error> for Refusal {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewKind {
    Latest,
    All,
}

impl ViewKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Latest => "latest",
            Self::All => "all",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct Member {
    pub entity: String,
    pub transaction: u64,
    pub ordinal: u16,
}

impl Member {
    pub fn new(entity: &str, id: VersionId) -> Self {
        Self {
            entity: entity.to_owned(),
            transaction: id.transaction,
            ordinal: id.ordinal,
        }
    }

    pub fn id(&self) -> VersionId {
        VersionId {
            transaction: self.transaction,
            ordinal: self.ordinal,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct GroupKey {
    pub view: ViewKind,
    pub term: String,
    pub frequency: u64,
    pub length: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct GroupHeader {
    pub view: ViewKind,
    pub frequency: u64,
    pub length: u64,
    pub count: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TermKey {
    pub view: ViewKind,
    pub frequency: u64,
    pub length: u64,
    pub created: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub schema: String,
    pub store_id: String,
    pub start: u64,
    pub through: u64,
    pub terms: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct TotalsFile {
    pub through: u64,
    pub latest: Corpus,
    pub all: Corpus,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StoredTx {
    pub sequence: u64,
    pub request_id: String,
    pub events: Vec<Version>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EntityVersion {
    pub id: VersionId,
    pub length: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LatestState {
    pub id: VersionId,
    pub length: Option<u64>,
    pub terms: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EntityState {
    pub entity: String,
    pub latest: Option<LatestState>,
    pub versions: Vec<EntityVersion>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Policy {
    pub label: String,
    pub denied: BTreeSet<String>,
}

impl Policy {
    pub fn open() -> Self {
        Self {
            label: "open".into(),
            denied: BTreeSet::new(),
        }
    }

    pub fn deny(label: &str, entity: &str) -> Self {
        let mut denied = BTreeSet::new();
        denied.insert(entity.to_owned());
        Self {
            label: label.into(),
            denied,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct QueryStats {
    pub term_keys_parsed: u64,
    pub publication_comparisons: u64,
    pub groups_enumerated: u64,
    pub empty_groups: u64,
    pub members_parsed: u64,
    pub docs_read: u64,
    pub files_read: u64,
    pub files_probed: u64,
    pub bytes_read: u64,
    pub policy_versions: u64,
    pub fallback_versions: u64,
    pub fallback_files: u64,
    pub fallback: bool,
}

impl QueryStats {
    pub fn examined(&self) -> u64 {
        self.groups_enumerated
            + self.members_parsed
            + self.docs_read
            + self.policy_versions
            + self.fallback_versions
    }

    pub fn probe(&mut self) {
        self.files_probed += 1;
    }

    pub fn charge(&mut self, limit: u64, units: u64, field: u8) -> Result<()> {
        if units > limit.saturating_sub(self.examined()) {
            return Err(Refusal::Limit);
        }
        match field {
            0 => self.groups_enumerated += units,
            1 => self.members_parsed += units,
            2 => self.docs_read += units,
            3 => self.policy_versions += units,
            _ => self.fallback_versions += units,
        }
        Ok(())
    }

    pub fn group(&mut self, limit: u64) -> Result<()> {
        self.charge(limit, 1, 0)
    }

    pub fn member(&mut self, limit: u64) -> Result<()> {
        self.charge(limit, 1, 1)
    }

    pub fn doc(&mut self, limit: u64) -> Result<()> {
        self.charge(limit, 1, 2)
    }

    pub fn policy(&mut self, limit: u64) -> Result<()> {
        self.charge(limit, 1, 3)
    }

    pub fn fallback(&mut self, limit: u64, units: u64) -> Result<()> {
        self.charge(limit, units, 4)
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct BuildStats {
    pub transactions: u64,
    pub events: u64,
    pub groups_touched: u64,
    pub groups_created: u64,
    pub group_reads: u64,
    pub group_read_members: u64,
    pub group_members_rewritten: u64,
    pub snapshots_written: u64,
    pub keys_appended: u64,
    pub entity_files_read: u64,
    pub entity_files_written: u64,
    pub doc_files_written: u64,
    pub tx_files_written: u64,
    pub totals_files_written: u64,
    pub meta_files_written: u64,
    pub manifest_appends: u64,
    pub manifest_entries: u64,
    pub manifest_bytes: u64,
    pub files_written: u64,
    pub bytes_written: u64,
    pub files_read: u64,
    pub bytes_read: u64,
    pub probes: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct OpenStats {
    pub files_read: u64,
    pub probes: u64,
    pub bytes_read: u64,
    pub manifest_files_read: u64,
    pub manifest_bytes: u64,
    pub manifest_entries: u64,
    pub meta_bytes: u64,
    pub group_files_verified: u64,
    pub group_bytes_verified: u64,
}

impl OpenStats {
    pub fn read_bytes(&mut self, bytes: usize) {
        self.files_read += 1;
        self.bytes_read += bytes as u64;
    }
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

pub fn term_counts(text: &str) -> (u64, BTreeMap<String, u64>) {
    let mut length = 0u64;
    let mut counts = BTreeMap::new();
    for word in words(text) {
        length += 1;
        *counts.entry(word).or_insert(0) += 1;
    }
    (length, counts)
}

pub fn version_measure(text: Option<&str>, terms: &[String]) -> (Option<u64>, u64) {
    let Some(body) = text else {
        return (None, 0);
    };
    let mut length = 0u64;
    let mut frequency = 0u64;
    let mut seen = vec![false; terms.len()];
    for word in words(body) {
        length += 1;
        if let Ok(i) = terms.binary_search(&word) {
            seen[i] = true;
            frequency += 1;
        }
    }
    if !seen.iter().all(|&found| found) {
        frequency = 0;
    }
    (Some(length), frequency)
}

pub fn score(length: u64, frequency: u64, corpus: Corpus) -> Result<SearchScore> {
    if corpus.documents == 0 || corpus.tokens < length || frequency == 0 {
        return Err(Refusal::Gap("invalid score inputs"));
    }
    let num = 4 * u128::from(frequency) * u128::from(corpus.tokens);
    let den =
        num + u128::from(corpus.tokens) + 3 * u128::from(length) * u128::from(corpus.documents);
    let narrow = |n: u128| u64::try_from(n).map_err(|_| Refusal::Invalid("score overflow"));
    Ok(SearchScore {
        numerator: narrow(num)?,
        denominator: narrow(den)?,
    })
}

pub fn ratio_key(score: SearchScore) -> (u64, u64) {
    fn gcd(mut a: u64, mut b: u64) -> u64 {
        while b != 0 {
            let r = a % b;
            a = b;
            b = r;
        }
        a
    }
    let g = gcd(score.numerator, score.denominator).max(1);
    (score.numerator / g, score.denominator / g)
}

pub fn id_key(id: VersionId) -> (u64, u16) {
    (id.transaction, id.ordinal)
}
