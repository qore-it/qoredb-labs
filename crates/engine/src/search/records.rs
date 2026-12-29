use super::{SearchSelector, words};
use crate::error::StorageResult;
use crate::schema::{METADATA, TEXT_KEY};
use crate::{Error, Result, Selector, StoreId, Version, VersionId, frame};
use redb::{ReadTransaction, ReadableTable, TableDefinition, WriteTransaction};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub(super) type Key = (u64, u16);
pub(super) type Posting = (u32, u64, u16);
pub(super) type Count = (u64, [u8; 32]);

pub(super) const DOCS: TableDefinition<Key, &[u8]> = TableDefinition::new("text.v1.versions");
pub(super) const TOTALS: TableDefinition<u64, &[u8]> = TableDefinition::new("text.v1.totals");
pub(super) const BUCKETS: TableDefinition<u32, Count> = TableDefinition::new("text.v1.buckets");
pub(super) const POSTINGS: TableDefinition<Posting, Count> =
    TableDefinition::new("text.v1.postings");

// Each long-vocabulary document gets one always-checked posting instead.
pub(super) const OVERFLOW: u32 = 1 << 16;
const MAX_BUCKETS: usize = 256;

pub(super) fn bucket(term: &str) -> u32 {
    let hash = Sha256::digest(term.as_bytes());
    u16::from_be_bytes([hash[0], hash[1]]).into()
}

#[cfg(test)]
thread_local!(static ANALYSES:std::cell::Cell<usize>=const{std::cell::Cell::new(0)});

#[cfg(test)]
pub(crate) fn analysis_count() -> usize {
    ANALYSES.get()
}

pub(super) fn analyze(version: &Version) -> (Document, BTreeSet<u32>) {
    #[cfg(test)]
    ANALYSES.set(ANALYSES.get() + 1);
    let mut buckets = BTreeSet::new();
    let tokens = version.operation.payload().map(|s| {
        let mut n = 0u32;
        for word in words(s) {
            n += 1;
            if buckets.len() <= MAX_BUCKETS {
                buckets.insert(bucket(&word));
            }
        }
        n
    });
    if buckets.len() > MAX_BUCKETS {
        buckets = BTreeSet::from([OVERFLOW]);
    }
    let doc = Document {
        first: version.predecessor.is_none(),
        tokens,
        next: None,
    };
    (doc, buckets)
}

pub(super) fn key(id: VersionId) -> Key {
    (id.transaction, id.ordinal)
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Document {
    pub first: bool,
    pub tokens: Option<u32>,
    pub next: Option<u64>,
}

impl Document {
    pub fn selected(&self, selector: SearchSelector, through: u64) -> bool {
        match selector {
            SearchSelector::All => true,
            SearchSelector::One(Selector::Latest) => self.next.is_none_or(|s| s > through),
            SearchSelector::One(Selector::Oldest) => self.first,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Corpus {
    pub documents: u64,
    pub tokens: u64,
}

impl Corpus {
    pub fn add(&mut self, tokens: u32) -> Result<()> {
        self.documents = increment(self.documents)?;
        self.tokens = self
            .tokens
            .checked_add(u64::from(tokens))
            .ok_or(Error::Limit("corpus length exhausted"))?;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Totals {
    pub latest: Corpus,
    pub oldest: Corpus,
    pub all: Corpus,
}

impl Totals {
    pub fn apply(&mut self, prior: Option<Document>, new: Document) -> Result<()> {
        if let Some(n) = prior.and_then(|p| p.tokens) {
            self.latest.documents = self
                .latest
                .documents
                .checked_sub(1)
                .ok_or(Error::Corrupt("negative document count"))?;
            self.latest.tokens = self
                .latest
                .tokens
                .checked_sub(n.into())
                .ok_or(Error::Corrupt("negative corpus length"))?;
        }
        if let Some(n) = new.tokens {
            self.latest.add(n)?;
            self.all.add(n)?;
            if new.first {
                self.oldest.add(n)?;
            }
        }
        Ok(())
    }
}

pub(super) fn increment(n: u64) -> Result<u64> {
    n.checked_add(1)
        .ok_or(Error::Limit("text index counter exhausted"))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct State {
    pub through: u64,
    pub versions: u64,
    pub buckets: u64,
    pub postings: u64,
}

fn guard(id: StoreId, key: impl Serialize, bytes: &[u8]) -> Result<[u8; 32]> {
    let mut h = Sha256::new();
    h.update(b"qoredb/text/v1\0");
    h.update(id.0);
    h.update(frame::canonical(&key)?);
    h.update(bytes);
    Ok(h.finalize().into())
}

pub(super) fn encode(id: StoreId, key: impl Serialize, value: &impl Serialize) -> Result<Vec<u8>> {
    let mut bytes = frame::canonical(value)?;
    let hash = guard(id, key, &bytes)?;
    bytes.extend_from_slice(&hash);
    Ok(bytes)
}

pub(super) fn decode<T: DeserializeOwned>(
    id: StoreId,
    key: impl Serialize,
    raw: &[u8],
) -> Result<T> {
    if !(33..=1024).contains(&raw.len()) {
        return Err(Error::Corrupt("invalid text record size"));
    }
    let (bytes, digest) = raw.split_at(raw.len() - 32);
    if guard(id, key, bytes)? != digest {
        return Err(Error::Corrupt("text record checksum mismatch"));
    }
    serde_json::from_slice(bytes).map_err(|_| Error::Corrupt("invalid text record"))
}

pub(super) fn count(id: StoreId, key: impl Serialize, n: u64) -> Result<Count> {
    Ok((n, guard(id, key, &n.to_be_bytes())?))
}

pub(super) fn checked(id: StoreId, key: impl Serialize, entry: Count) -> Result<u64> {
    if entry.0 == 0 || count(id, key, entry.0)? != entry {
        return Err(Error::Corrupt("invalid text posting count or identity"));
    }
    Ok(entry.0)
}

pub(super) fn read_state(
    table: &impl ReadableTable<u8, &'static [u8]>,
    id: StoreId,
) -> Result<Option<State>> {
    let Some(row) = table.get(TEXT_KEY).storage()? else {
        return Ok(None);
    };
    let (unicode, state): ((u8, u8, u8), State) = decode(id, "manifest", row.value())?;
    if unicode != char::UNICODE_VERSION {
        return Err(Error::Unsupported("incompatible Unicode text index"));
    }
    Ok(Some(state))
}

pub(super) fn load(tx: &ReadTransaction, id: StoreId) -> Result<Option<State>> {
    read_state(&tx.open_table(METADATA).storage()?, id)
}

pub(super) fn save(tx: &WriteTransaction, id: StoreId, state: State) -> Result<()> {
    let raw = encode(id, "manifest", &(char::UNICODE_VERSION, state))?;
    tx.open_table(METADATA)
        .storage()?
        .insert(TEXT_KEY, raw.as_slice())
        .storage()?;
    Ok(())
}

pub(super) fn totals_at(
    table: &impl ReadableTable<u64, &'static [u8]>,
    id: StoreId,
    sequence: u64,
) -> Result<Totals> {
    if sequence == 0 {
        return Ok(Totals::default());
    }
    let row = table
        .get(sequence)
        .storage()?
        .ok_or(Error::Corrupt("missing text statistics"))?;
    decode(id, ("totals", sequence), row.value())
}

pub(super) fn document(
    table: &impl ReadableTable<Key, &'static [u8]>,
    id: StoreId,
    key: Key,
) -> Result<Document> {
    let row = table
        .get(key)
        .storage()?
        .ok_or(Error::Corrupt("missing text version"))?;
    let doc: Document = decode(id, ("doc", key), row.value())?;
    if doc.next.is_some_and(|next| next <= key.0) {
        return Err(Error::Corrupt("invalid text version interval"));
    }
    Ok(doc)
}
