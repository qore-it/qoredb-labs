//! Selectors and ranked text over the stored projection, not native answers.

use std::collections::BTreeSet;

use qoredb::handoff::branches::{Document, Edit, Hit, Point, Query, Score, Select, View};
use qoredb::quorum::{Leader, Network};
use qoredb::{Cut, PageLimits, Selector, Version};

use super::Mirror;
use super::layout::{self, storage};
use super::verify;
use crate::Result;

const MARKER: u8 = u8::MAX;
const MAX_VERSIONS_PER_KEY: usize = 4096;
const MAX_STUDY: usize = 65536;

fn tokenize(text: &str) -> Vec<String> {
    text.split_ascii_whitespace()
        .map(str::to_ascii_lowercase)
        .collect()
}

fn document(version: &Version) -> Result<Document> {
    match &version.operation {
        qoredb::Operation::Put { payload } => serde_json::from_str(payload)
            .map_err(|error| format!("invalid mirrored document: {error}")),
        _ => Err("mirrored row is not a document".into()),
    }
}

fn history(mirror: &Mirror, cut: Cut, branch: u32, key: u8) -> Result<Vec<Document>> {
    let entity = layout::key_entity(mirror.format, branch, key);
    let limits = PageLimits {
        rows: 64,
        bytes: 8 * 1024 * 1024,
        examined: 512,
    };
    let mut docs = Vec::new();
    let mut after = 0u64;
    loop {
        let page = storage(mirror.store.history(cut, &entity, after, limits))?;
        for version in &page.items {
            let doc = document(version)?;
            if doc.key != key {
                return Err("stored document key disagrees with its row".into());
            }
            docs.push(doc);
        }
        if docs.len() > MAX_VERSIONS_PER_KEY {
            return Err("per-key study bound exceeded".into());
        }
        match page.next {
            Some(next) if next > after => after = next,
            Some(_) => return Err("history did not advance".into()),
            None => break,
        }
    }
    Ok(docs)
}

fn branch_point(
    mirror: &Mirror,
    cut: Cut,
    branch: u32,
    key: u8,
    selector: Selector,
) -> Result<Option<Document>> {
    let entity = layout::key_entity(mirror.format, branch, key);
    match storage(mirror.store.point(cut, &entity, selector))? {
        Some(version) => Ok(Some(document(&version)?)),
        None => Ok(None),
    }
}

fn latest(mirror: &Mirror, cut: Cut, key: u8) -> Result<Option<Document>> {
    let mut best: Option<Document> = None;
    for &branch in &mirror.branches {
        if let Some(doc) = branch_point(mirror, cut, branch, key, Selector::Latest)?
            && best
                .as_ref()
                .is_none_or(|old| doc.id.transaction > old.id.transaction)
        {
            best = Some(doc);
        }
    }
    Ok(best)
}

fn oldest(mirror: &Mirror, cut: Cut, key: u8) -> Result<Option<Document>> {
    let mut best: Option<Document> = None;
    for &branch in &mirror.branches {
        if let Some(doc) = branch_point(mirror, cut, branch, key, Selector::Oldest)?
            && best
                .as_ref()
                .is_none_or(|old| doc.id.transaction < old.id.transaction)
        {
            best = Some(doc);
        }
    }
    Ok(best)
}

fn effective(mirror: &Mirror, cut: Cut, key: u8, time: i64) -> Result<Option<Document>> {
    let mut best: Option<Document> = None;
    for &branch in &mirror.branches {
        if let Some(doc) = branch_point(mirror, cut, branch, key, Selector::EventTime(time))?
            && best
                .as_ref()
                .is_none_or(|old| (doc.time, doc.id.transaction) > (old.time, old.id.transaction))
        {
            best = Some(doc);
        }
    }
    Ok(best)
}

fn exact(mirror: &Mirror, cut: Cut, key: u8, id: qoredb::VersionId) -> Result<Option<Document>> {
    if id.transaction == 0 {
        return Ok(None);
    }
    for &branch in &mirror.branches {
        for doc in history(mirror, cut, branch, key)? {
            if doc.id == id {
                return Ok(Some(doc));
            }
        }
    }
    Ok(None)
}

fn one(mirror: &Mirror, cut: Cut, key: u8, select: Select) -> Result<Option<Document>> {
    match select {
        Select::Latest => latest(mirror, cut, key),
        Select::Oldest => oldest(mirror, cut, key),
        Select::Effective(time) => effective(mirror, cut, key, time),
        Select::Exact(id) => exact(mirror, cut, key, id),
        Select::All => Err("all is a page selector".into()),
    }
}

fn selected(mirror: &Mirror, cut: Cut, key: u8, select: Select) -> Result<Vec<Document>> {
    if select != Select::All {
        return Ok(one(mirror, cut, key, select)?.into_iter().collect());
    }
    if !mirror.keys.contains(&key) {
        return Ok(Vec::new());
    }
    let mut docs = Vec::new();
    for &branch in &mirror.branches {
        docs.extend(history(mirror, cut, branch, key)?);
    }
    docs.sort_by_key(|doc| (doc.id.transaction, doc.id.ordinal));
    Ok(docs)
}

fn hidden(mirror: &Mirror, cut: Cut) -> Result<BTreeSet<u8>> {
    let mut keys = BTreeSet::new();
    for &key in &mirror.keys {
        if let Some(doc) = latest(mirror, cut, key)?
            && matches!(doc.edit, Edit::Denied | Edit::Erased)
        {
            keys.insert(key);
        }
    }
    Ok(keys)
}

struct Candidate {
    key: u8,
    id: qoredb::VersionId,
    freq: u64,
    length: u64,
    score: Option<Score>,
    doc: Document,
}

#[derive(Default)]
struct Corpus {
    n: u64,
    length: u64,
    hits: Vec<Candidate>,
}

impl Corpus {
    fn inspect(&mut self, doc: Document, q: &Query, terms: &BTreeSet<String>) {
        if q.text.is_none() {
            if doc.edit.text().is_some() || matches!(q.select, Select::All | Select::Exact(_)) {
                self.add(doc, 0, 0);
            }
            return;
        }
        let Some(body) = doc.edit.text() else {
            return;
        };
        let tokens = tokenize(body);
        let length = tokens.len() as u64;
        self.n += 1;
        self.length += length;
        let mut found = BTreeSet::new();
        let mut frequency = 0u64;
        for token in &tokens {
            if terms.contains(token) {
                found.insert(token);
                frequency += 1;
            }
        }
        if found.len() == terms.len() {
            self.add(doc, length, frequency);
        }
    }

    fn add(&mut self, doc: Document, length: u64, freq: u64) {
        self.hits.push(Candidate {
            key: doc.key,
            id: doc.id,
            freq,
            length,
            score: None,
            doc,
        });
    }

    fn rank(mut self, q: &Query) -> Vec<Hit> {
        self.hits.retain(|hit| (q.start..q.end).contains(&hit.key));
        if q.text.is_some() {
            for hit in &mut self.hits {
                let numerator = 4 * hit.freq * self.length;
                hit.score = Some(Score {
                    numerator,
                    denominator: numerator + self.length + 3 * hit.length * self.n,
                });
            }
        }
        self.hits.sort_by(|a, b| {
            let order = match (&a.score, &b.score) {
                (Some(x), Some(y)) => (u128::from(y.numerator) * u128::from(x.denominator))
                    .cmp(&(u128::from(x.numerator) * u128::from(y.denominator))),
                _ => std::cmp::Ordering::Equal,
            };
            order.then_with(|| {
                (a.key, a.id.transaction, a.id.ordinal).cmp(&(
                    b.key,
                    b.id.transaction,
                    b.id.ordinal,
                ))
            })
        });
        self.hits
            .into_iter()
            .map(|hit| Hit {
                doc: hit.doc,
                score: hit.score,
            })
            .collect()
    }
}

pub(super) fn point(
    mirror: &Mirror,
    leader: &Leader<impl Network>,
    actor: u32,
    view: &View,
    key: u8,
    sel: Select,
) -> Result<Point> {
    if key == MARKER {
        return Err("the reserved marker key is not addressable".into());
    }
    if sel == Select::All {
        return Err("all is a page selector".into());
    }
    let local = verify::authorize(mirror, leader, actor, view)?;
    let cut = layout::local_cut(mirror, local)?;
    let document = if mirror.keys.contains(&key) {
        one(mirror, cut, key, sel)?
    } else {
        None
    };
    verify::admit(leader, actor, view)?;
    Ok(Point {
        view: view.clone(),
        key,
        select: sel,
        document,
    })
}

pub(super) fn hits(
    mirror: &Mirror,
    leader: &Leader<impl Network>,
    actor: u32,
    view: &View,
    q: &Query,
) -> Result<Vec<Hit>> {
    if q.start >= q.end || q.text.as_ref().is_some_and(|text| text.len() > 4096) {
        return Err("invalid query bounds or text length".into());
    }
    let terms: BTreeSet<String> = q
        .text
        .as_deref()
        .map(tokenize)
        .unwrap_or_default()
        .into_iter()
        .collect();
    if q.text.is_some() && terms.is_empty() {
        return Err("query text has no terms".into());
    }
    let local = verify::authorize(mirror, leader, actor, view)?;
    let cut = layout::local_cut(mirror, local)?;
    let hidden = hidden(mirror, cut)?;
    let mut corpus = Corpus::default();
    let mut study = 0usize;
    for &key in &mirror.keys {
        if hidden.contains(&key) {
            continue;
        }
        let docs = selected(mirror, cut, key, q.select)?;
        study += docs.len();
        if study > MAX_STUDY {
            return Err("query study bound exceeded".into());
        }
        for doc in docs {
            corpus.inspect(doc, q, &terms);
        }
    }
    let examined = mirror.counters.query_docs.get();
    mirror
        .counters
        .query_docs
        .set(examined.saturating_add(study as u64));
    let answers = corpus.rank(q);
    verify::admit(leader, actor, view)?;
    Ok(answers)
}
