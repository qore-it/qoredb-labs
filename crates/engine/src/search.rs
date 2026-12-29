//! Ranked reads of the ordinary, single-domain store.

mod index;
mod query;
mod records;

use crate::{
    BranchCut, BranchSearchHit, BranchSearchPage, Cut, Error, MAX_FRAME_BYTES, Result, Selector,
    Store, Version, VersionId,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt::Write;

pub use index::TextProgress;
pub(crate) use index::{TextBatch, on_commit, verify_page};
#[cfg(test)]
pub(crate) use records::analysis_count;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum SearchSelector {
    One(Selector),
    All,
}

impl SearchSelector {
    pub(crate) fn label(self) -> String {
        match self {
            Self::All => "all".into(),
            Self::One(s) => s.label(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SearchOptions {
    pub selector: SearchSelector,
    pub rows: usize,
    pub bytes: usize,
    pub examined: usize,
    pub after: Option<String>,
    /// Bypass the text index and compute the answer from transaction frames.
    pub scan: bool,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            selector: SearchSelector::One(Selector::Latest),
            rows: 20,
            bytes: MAX_FRAME_BYTES,
            examined: 100_000,
            after: None,
            scan: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchPath {
    Index,
    Scan,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub struct SearchScore {
    pub numerator: u64,
    pub denominator: u64,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct SearchHit {
    pub version: Version,
    pub score: SearchScore,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct SearchPage {
    pub cut: Cut,
    pub branch: &'static str,
    pub selector: String,
    pub terms: Vec<String>,
    pub path: SearchPath,
    pub documents: u64,
    pub tokens: u64,
    pub total_hits: usize,
    pub items: Vec<SearchHit>,
    pub next: Option<String>,
    pub examined: usize,
    pub decoded_bytes: usize,
}

impl Store {
    /// Rank the selected live versions at `cut`. A work limit never produces
    /// a partially ranked answer. A continuation repeats the same query and cut.
    pub fn search(&self, cut: Cut, text: &str, options: &SearchOptions) -> Result<SearchPage> {
        if self.extents.is_some() {
            return Err(Error::Unsupported("search requires a one-file store"));
        }
        let terms = query_terms(cut, text, options)?;
        self.observe(|| {
            let tx = crate::read::snapshot_at(&self.db, cut)?;
            query::run(&tx, cut, terms, options, None, self.tier.as_ref())
        })
    }

    /// Rank only versions visible on this lineage; main postings cannot prove
    /// absence or supply statistics for a fork.
    pub fn branch_search(
        &self,
        cut: &BranchCut,
        text: &str,
        options: &SearchOptions,
    ) -> Result<BranchSearchPage> {
        let cursor_scope = Cut {
            store_id: cut.branch_id,
            sequence: cut.sequence,
        };
        let terms = query_terms(cursor_scope, text, options)?;
        self.observe(|| {
            let view = crate::branch::Snapshot::at(self, cut)?;
            let page = query::run(
                &view.read,
                cursor_scope,
                terms,
                options,
                Some(&view),
                self.tier.as_ref(),
            )?;
            let items = page
                .items
                .into_iter()
                .map(|hit| {
                    Ok(BranchSearchHit {
                        version: view.label(hit.version)?,
                        score: hit.score,
                    })
                })
                .collect::<Result<_>>()?;
            Ok(BranchSearchPage {
                cut: cut.clone(),
                branch: cut.branch.clone(),
                selector: page.selector,
                terms: page.terms,
                path: page.path,
                documents: page.documents,
                tokens: page.tokens,
                total_hits: page.total_hits,
                items,
                next: page.next,
                examined: page.examined,
                decoded_bytes: page.decoded_bytes,
            })
        })
    }
}

fn query_terms(cut: Cut, text: &str, options: &SearchOptions) -> Result<Vec<String>> {
    if !(1..=256).contains(&options.rows)
        || !(1..=crate::types::MAX_RETURN_BYTES).contains(&options.bytes)
        || !(1..=1_000_000).contains(&options.examined)
    {
        return Err(Error::Invalid("invalid search budget"));
    }
    if text.len() > 4096 {
        return Err(Error::Limit("query exceeds 4096 bytes"));
    }
    let terms = words(text).collect::<BTreeSet<_>>();
    if !(1..=16).contains(&terms.len()) {
        return Err(Error::Invalid("search requires 1..=16 distinct terms"));
    }
    if let Some(after) = &options.after
        && search_cursor_sequence(after)? != cut.sequence
    {
        return Err(Error::Invalid("cursor is for a different cut"));
    }
    Ok(terms.into_iter().collect())
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
}

fn cursor(
    cut: Cut,
    terms: &[String],
    selector: SearchSelector,
    id: VersionId,
    score: SearchScore,
) -> Result<String> {
    let mut h = Sha256::new();
    h.update(b"qoredb/search/after/v1\0");
    h.update(crate::frame::canonical(&(
        cut,
        terms,
        selector.label(),
        id,
        score,
    ))?);
    let mut token = format!("s1.{}.{}.{}.", cut.sequence, id.transaction, id.ordinal);
    for byte in h.finalize() {
        write!(token, "{byte:02x}").expect("writing a String");
    }
    Ok(token)
}

/// Recover the original sequence for pinning. `search` checks the full binding.
pub fn search_cursor_sequence(token: &str) -> Result<u64> {
    cursor_parts(token).map(|(sequence, _)| sequence)
}

fn cursor_parts(token: &str) -> Result<(u64, VersionId)> {
    let invalid = || Error::Invalid("invalid search cursor");
    if token.len() > 128 {
        return Err(invalid());
    }
    let mut parts = token.split('.');
    if parts.next() != Some("s1") {
        return Err(invalid());
    }
    let sequence = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(invalid)?;
    let transaction = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(invalid)?;
    let ordinal = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(invalid)?;
    let digest = parts.next().ok_or_else(invalid)?;
    if parts.next().is_some()
        || digest.len() != 64
        || !digest.bytes().all(|b| b.is_ascii_hexdigit())
        || !(1..=sequence).contains(&transaction)
    {
        return Err(invalid());
    }
    Ok((
        sequence,
        VersionId {
            transaction,
            ordinal,
        },
    ))
}

#[cfg(test)]
mod tests;
