//! Version selection, grants, corpus statistics and the independent ranked scan.

use crate::grant::Grant;
use crate::model::{History, Version, VersionId, token_count, words};
use std::collections::{BTreeMap, BTreeSet};

pub const VISIBILITY_BYTES: u64 = 16;
pub const PAGE_BYTES: u64 = 4160;
pub const GUARD_BYTES: u64 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Latest,
    Effective(i64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantScope {
    Reenact(u64),
    Current,
}

#[derive(Clone, Debug)]
pub struct View {
    pub name: &'static str,
    pub branch: u16,
    pub cut: u64,
    pub selection: Selection,
    pub scope: GrantScope,
}

impl View {
    pub fn grant(&self, history: &History) -> Grant {
        match self.scope {
            GrantScope::Reenact(policy) => Grant::at(history, policy),
            GrantScope::Current => Grant::current(history),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Doc {
    pub id: VersionId,
    pub key: u32,
    pub time: i64,
    pub text: String,
    pub tokens: u64,
}

#[derive(Clone, Debug)]
pub struct Ineligible {
    pub id: VersionId,
    pub key: u32,
    pub reason: &'static str,
}

#[derive(Clone, Debug)]
pub struct TieNote {
    pub key: u32,
    pub winner: VersionId,
    pub loser: VersionId,
    pub time: i64,
}

#[derive(Clone, Debug)]
pub struct ViewCorpus {
    pub name: &'static str,
    pub branch: u16,
    pub cut_position: u64,
    pub selection: Selection,
    pub policy: u64,
    pub docs: Vec<Doc>,
    pub n: u64,
    pub total_tokens: u64,
    pub visible_versions: usize,
    pub deleted: Vec<u32>,
    pub ineligible: Vec<Ineligible>,
    pub cross_branch_versions: usize,
    pub uninherited_parent_versions: usize,
    pub foreign_domain_versions: usize,
    pub tie_resolved: usize,
    pub tie_example: Option<TieNote>,
    pub grant: Grant,
}

impl ViewCorpus {
    pub fn visible_ids(&self) -> BTreeSet<VersionId> {
        self.docs.iter().map(|doc| doc.id).collect()
    }

    pub fn selection_label(&self) -> &'static str {
        match self.selection {
            Selection::Latest => "latest",
            Selection::Effective(_) => "effective-time",
        }
    }

    pub fn metadata_bytes(&self) -> u64 {
        u64::try_from(self.visible_versions).expect("bounded") * VISIBILITY_BYTES
    }

    pub fn body_bytes(&self) -> u64 {
        self.docs
            .iter()
            .map(|doc| u64::try_from(doc.text.len()).expect("bounded"))
            .sum()
    }
}

fn better(selection: Selection, left: &Version, right: &Version) -> bool {
    match selection {
        Selection::Latest => {
            (left.id.position, left.id.ordinal) > (right.id.position, right.id.ordinal)
        }
        Selection::Effective(_) => {
            (left.time, left.id.position, left.id.ordinal)
                > (right.time, right.id.position, right.id.ordinal)
        }
    }
}

pub fn materialize(history: &History, view: &View) -> Result<ViewCorpus, String> {
    let limit = view.cut;
    let grant = view.grant(history);
    if limit > history.max_position || grant.policy > history.policy_tip {
        return Err("future grant or cut".into());
    }
    if grant.blocked.contains(&u32::from(view.branch)) {
        return Err("blocked branch".into());
    }
    let versions = history
        .branch_versions(view.branch, limit)
        .map_err(|error| error.to_string())?;
    let visible_versions = versions.len();
    let mut cross_branch_versions = 0usize;
    let mut uninherited_parent_versions = 0usize;
    let mut foreign_domain_versions = 0usize;
    let prefix = if view.branch == 0 {
        0
    } else {
        history
            .fork_for(view.branch)
            .map(|fork| fork.base_through)
            .ok_or_else(|| format!("branch {} is not defined", view.branch))?
    };
    for version in &versions {
        if version.domain != history.domain {
            foreign_domain_versions += 1;
        }
    }
    for transaction in &history.transactions {
        if transaction.position > limit {
            continue;
        }
        for _ in &transaction.versions {
            if transaction.branch == view.branch {
                continue;
            }
            if transaction.branch == 0 && view.branch != 0 && transaction.position <= prefix {
                continue;
            }
            if transaction.branch == 0 && view.branch != 0 {
                uninherited_parent_versions += 1;
            } else {
                cross_branch_versions += 1;
            }
        }
    }
    let mut grouped: BTreeMap<u32, Vec<&Version>> = BTreeMap::new();
    for version in versions {
        if matches!(view.selection, Selection::Effective(t) if version.time>t) {
            continue;
        }
        grouped.entry(version.key).or_default().push(version);
    }
    let mut docs = Vec::new();
    let mut deleted = Vec::new();
    let mut ineligible = Vec::new();
    let mut tie_resolved = 0usize;
    let mut tie_example = None;
    for (key, mut candidates) in grouped {
        candidates.sort_by(|left, right| {
            if better(view.selection, left, right) {
                std::cmp::Ordering::Greater
            } else if better(view.selection, right, left) {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        });
        let chosen = *candidates.last().expect("nonempty group");
        if candidates.len() > 1 {
            let previous = candidates[candidates.len() - 2];
            let tied = match view.selection {
                Selection::Latest => previous.id.position == chosen.id.position,
                Selection::Effective(_) => previous.time == chosen.time,
            };
            if tied {
                tie_resolved += 1;
                if tie_example.is_none() {
                    tie_example = Some(TieNote {
                        key,
                        winner: chosen.id,
                        loser: previous.id,
                        time: chosen.time,
                    });
                }
            }
        }
        let state = grant.state(key);
        if !state.allowed() {
            ineligible.push(Ineligible {
                id: chosen.id,
                key,
                reason: state.label(),
            });
            continue;
        }
        if !chosen.live() {
            deleted.push(key);
            continue;
        }
        let Some(text) = chosen.text() else {
            continue;
        };
        docs.push(Doc {
            id: chosen.id,
            key,
            time: chosen.time,
            text: text.to_string(),
            tokens: u64::try_from(token_count(text)).expect("bounded"),
        });
    }
    docs.sort_by_key(|doc| doc.id);
    let n = u64::try_from(docs.len()).expect("bounded");
    let total_tokens = docs.iter().map(|doc| doc.tokens).sum();
    Ok(ViewCorpus {
        name: view.name,
        branch: view.branch,
        cut_position: limit,
        selection: view.selection,
        policy: grant.policy,
        docs,
        n,
        total_tokens,
        visible_versions,
        deleted,
        ineligible,
        cross_branch_versions,
        uninherited_parent_versions,
        foreign_domain_versions,
        tie_resolved,
        tie_example,
        grant,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub id: VersionId,
    pub key: u32,
    pub freq: u64,
    pub len: u64,
    pub num: u128,
    pub den: u128,
    pub ppm: u64,
}

pub fn term_frequencies(text: &str, terms: &BTreeSet<&str>) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    if terms.is_empty() {
        return out;
    }
    for word in words(text) {
        if terms.contains(word.norm.as_str()) {
            *out.entry(word.norm).or_default() += 1;
        }
    }
    out
}

pub fn rank(corpus: &ViewCorpus, terms: &[String]) -> Vec<Hit> {
    let wanted: BTreeSet<&str> = terms.iter().map(String::as_str).collect();
    let mut frequencies: BTreeMap<VersionId, u64> = BTreeMap::new();
    for doc in &corpus.docs {
        let counts = term_frequencies(&doc.text, &wanted);
        if counts.len() == wanted.len() && !wanted.is_empty() {
            let sum: u64 = counts.values().sum();
            frequencies.insert(doc.id, sum);
        }
    }
    rank_frequencies(corpus, &frequencies)
}

pub fn rank_frequencies(corpus: &ViewCorpus, frequencies: &BTreeMap<VersionId, u64>) -> Vec<Hit> {
    rank_with_stats(corpus, frequencies, corpus.n, corpus.total_tokens)
}

pub fn rank_with_stats(
    corpus: &ViewCorpus,
    frequencies: &BTreeMap<VersionId, u64>,
    n: u64,
    total: u64,
) -> Vec<Hit> {
    let mut hits = Vec::new();
    for doc in &corpus.docs {
        let Some(&freq) = frequencies.get(&doc.id) else {
            continue;
        };
        if freq == 0 {
            continue;
        }
        let weighted = 4 * u128::from(freq) * u128::from(total);
        let den = weighted + u128::from(total) + 3 * u128::from(doc.tokens) * u128::from(n);
        if den == 0 {
            continue;
        }
        hits.push(Hit {
            id: doc.id,
            key: doc.key,
            freq,
            len: doc.tokens,
            num: weighted,
            den,
            ppm: u64::try_from(weighted * 1_000_000 / den).unwrap_or(u64::MAX),
        });
    }
    hits.sort_by(|left, right| {
        let left_score = left.num * right.den;
        let right_score = right.num * left.den;
        right_score
            .cmp(&left_score)
            .then_with(|| left.key.cmp(&right.key))
            .then_with(|| left.id.cmp(&right.id))
    });
    hits
}

pub fn scan_term(corpus: &ViewCorpus, term: &str) -> BTreeMap<VersionId, u64> {
    let mut out = BTreeMap::new();
    for doc in &corpus.docs {
        let count = words(&doc.text)
            .iter()
            .filter(|word| word.norm == term)
            .count();
        if count > 0 {
            out.insert(doc.id, u64::try_from(count).expect("bounded"));
        }
    }
    out
}

pub fn guarded_sequential(bytes: u64) -> u64 {
    bytes.saturating_mul(PAGE_BYTES).div_ceil(GUARD_BYTES)
}
