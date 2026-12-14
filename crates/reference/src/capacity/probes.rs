use crate::{
    Result, encode, ns,
    oracle::Oracle,
    queries::{self, query},
    script::{self, actor},
    sha,
};
use qoredb::handoff::branches::{Delivery, Document, Hit, Query, Select, View};
use qoredb::quorum::{Answer, Read};
use qoredb_reference::{checked, local::Service, stream::Subscription, view};
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Trace {
    pub through: u64,
    pub branch: u32,
    pub pages: [u64; 4],
    pub hits: [usize; 4],
    pub subscriber_pages: usize,
    pub positions: Vec<u64>,
    pub digest: String,
}

#[derive(Debug, Default, Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Work {
    pub point_ns: u64,
    pub ranked_ns: u64,
    pub effective_ns: u64,
    pub history_ns: u64,
    pub stream_ns: u64,
    pub oracle_ns: u64,
    pub total_ns: u64,
}

impl Work {
    pub fn add(&mut self, w: Self) {
        self.point_ns += w.point_ns;
        self.ranked_ns += w.ranked_ns;
        self.effective_ns += w.effective_ns;
        self.history_ns += w.history_ns;
        self.stream_ns += w.stream_ns;
        self.oracle_ns += w.oracle_ns;
        self.total_ns += w.total_ns;
    }
}

fn points() -> [(u8, Select); 8] {
    [
        (0, Select::Latest),
        (0, Select::Effective(20)),
        (0, Select::Oldest),
        (0, script::exact(6)),
        (9, Select::Latest),
        (8, Select::Latest),
        (31, Select::Latest),
        (230, Select::Latest),
    ]
}
fn requests() -> [Query; 4] {
    [
        query(Select::Latest, Some("red")),
        query(Select::Effective(20), Some("red")),
        query(Select::Effective(20), None),
        Query {
            end: 2,
            ..query(Select::All, None)
        },
    ]
}

fn visible(
    oracle: &Oracle,
    v: &View,
    root: &View,
) -> (Vec<Option<Document>>, [Vec<Hit>; 4], Vec<Delivery>) {
    let rows = points().map(|(key, s)| oracle.point(v, key, s)).to_vec();
    let found = requests().map(|q| oracle.page(v, &q));
    let mut feed = oracle.feed(root);
    feed.retain(|d| d.position > root.cut.through - 4);
    (rows, found, feed)
}

fn trace(
    v: &View,
    answers: &(Vec<Option<Document>>, [Vec<Hit>; 4], Vec<Delivery>),
    pages: [u64; 4],
    subscriber_pages: usize,
) -> Result<Trace> {
    Ok(Trace {
        through: v.cut.through,
        branch: v.branch,
        pages,
        hits: answers.1.each_ref().map(|a| a.len()),
        subscriber_pages,
        positions: answers.2.iter().map(|d| d.position).collect(),
        digest: sha(&encode(answers)?),
    })
}

pub(super) fn branch(i: u64) -> u32 {
    if i % 3 == 2 { 1 + (i % 2) as u32 } else { 0 }
}

pub(super) fn read(
    l: &Service,
    oracle: &Oracle,
    sub: &mut Subscription,
    index: u64,
    at: Option<u64>,
) -> Result<(Trace, Work)> {
    let start = Instant::now();
    let b = branch(index);
    let a = actor(b);
    let v = view(l, a, b, at)?;
    let mut docs = vec![];
    for (key, s) in points() {
        let Answer::Point(p) = checked(l.read(a, Read::Point(v.clone(), key, s)))? else {
            return Err("not a point".into());
        };
        if p.key != key || p.select != s || p.view != v {
            return Err("point scope changed".into());
        }
        docs.push(p.document);
    }
    let mut work = Work {
        point_ns: ns(start),
        ..Work::default()
    };
    let mut keys: [Vec<Hit>; 4] = std::array::from_fn(|_| vec![]);
    let mut pages = [0; 4];
    for (i, q) in requests().iter().enumerate() {
        let begin = Instant::now();
        (keys[i], pages[i]) = queries::native(l, &v, q, None)?;
        let elapsed = ns(begin);
        match i {
            0 => work.ranked_ns = elapsed,
            1 | 2 => work.effective_ns += elapsed,
            _ => work.history_ns = elapsed,
        }
    }
    let now = Instant::now();
    let root = if b == 0 {
        v.clone()
    } else {
        view(l, 0, 0, at)?
    };
    if sub.view().cut.through + 4 != root.cut.through {
        return Err("subscriber behind by more than a group".into());
    }
    sub.follow(root.clone())?;
    let (feed, scanned) = queries::stream(l, sub)?;
    work.stream_ns = ns(now);
    let check = Instant::now();
    let answers = (docs, keys, feed);
    if answers != visible(oracle, &v, &root) {
        return Err(format!("live read mismatch at {}", root.cut.through));
    }
    let certificate = trace(&v, &answers, pages, scanned)?;
    work.oracle_ns = ns(check);
    work.total_ns = ns(start);
    Ok((certificate, work))
}

pub(super) fn verify(l: &Service, oracle: &Oracle, index: u64, stored: &Trace) -> Result<()> {
    let b = branch(index);
    let scope = view(l, actor(b), b, Some(stored.through))?;
    let root = view(l, 0, 0, Some(stored.through))?;
    // The final policy redacts key 31. Reconstruct the original policy from the input prefix.
    let answers = visible(oracle, &scope, &root);
    let pages = answers
        .1
        .each_ref()
        .map(|q| q.len().div_ceil(queries::PAGE).max(1) as u64);
    if trace(&scope, &answers, pages, 2)? != *stored {
        return Err("altered mixed answers".into());
    }
    Ok(())
}
