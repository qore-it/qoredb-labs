use crate::{
    encode, ns, read,
    script::{self, History, actor},
    sha, write,
};
use qoredb::{
    handoff::branches::{Cursor, Delivery, Edit, Hit, Query, Select, View},
    quorum::{Answer, Leader, Network, Read},
};
use qoredb_reference::{Result, checked, local::Service, stream::Subscription, view};
use serde::{Deserialize, Serialize};
use std::{path::Path, time::Instant};

pub const PAGE: usize = 3;

pub fn query(sel: Select, text: Option<&str>) -> Query {
    Query {
        select: sel,
        start: 0,
        end: 48,
        text: text.map(String::from),
    }
}

pub fn native<N: Network>(
    leader: &Leader<N>,
    v: &View,
    q: &Query,
    mut cursor: Option<Cursor>,
) -> Result<(Vec<Hit>, u64)> {
    let mut hits = vec![];
    let mut pages = 0;
    loop {
        let Answer::Hits(page) = checked(leader.read(
            actor(v.branch),
            Read::Page(v.clone(), q.clone(), cursor, PAGE),
        ))?
        else {
            return Err("not a result page".into());
        };
        if page.view != *v
            || page.query.as_ref() != Some(q)
            || page.items.len() > PAGE
            || pages > 512
        {
            return Err("wrong or unbounded result page".into());
        }
        pages += 1;
        hits.extend(page.items);
        cursor = page.next;
        if cursor.is_none() {
            return Ok((hits, pages));
        }
    }
}

pub fn stream<N: Network>(
    leader: &Leader<N>,
    sub: &mut Subscription,
) -> Result<(Vec<Delivery>, usize)> {
    let mut all = vec![];
    let mut pages = 0;
    while !sub.drained() {
        sub.consume(leader, actor(sub.view().branch), PAGE, |items| {
            all.extend_from_slice(items);
            Ok(())
        })?;
        pages += 1;
        if pages > 512 {
            return Err("stream failed to make progress".into());
        }
    }
    Ok((all, pages))
}

#[derive(Default, Serialize, Deserialize, Debug, PartialEq, Eq, Clone)]
#[serde(deny_unknown_fields)]
pub struct Exam {
    pub branch: u32,
    pub cut: u64,
    pub policy: u64,
    pub points: usize,
    pub ranges: usize,
    pub pages: u64,
    pub hits: usize,
    pub deliveries: usize,
    pub feed_pages: usize,
    pub digest: String,
}

/// Re-run against a restored membership with new grants, not a cached projection.
pub fn audit<N: Network>(leader: &Leader<N>, h: &History, branch: u32, cut: u64) -> Result<Exam> {
    let a = actor(branch);
    let v = view(leader, a, branch, Some(cut))?;
    let mut sub = Subscription::new(a, v.clone());
    let (feed, feed_pages) = stream(leader, &mut sub)?;
    if feed != h.oracle.feed(&v) {
        return Err(format!("branch {branch}@{cut} feed differs"));
    }
    let mut transcript = encode(&feed)?;
    let mut report = Exam {
        branch,
        cut,
        policy: v.policy,
        deliveries: feed.len(),
        feed_pages,
        ..Exam::default()
    };
    for (key, sel) in [
        (0, Select::Latest),
        (0, Select::Oldest),
        (0, Select::Effective(20)),
        (0, Select::Effective(i64::MIN)),
        (0, Select::Effective(i64::MAX)),
        (0, script::exact(6)),
        (0, script::exact(7)),
        (0, script::exact(10)),
        (8, Select::Latest),
        (9, Select::Latest),
        (16, Select::Effective(4)),
        (31, Select::Latest),
        (230, Select::Latest),
    ] {
        let Answer::Point(point) = checked(leader.read(a, Read::Point(v.clone(), key, sel)))?
        else {
            return Err("wrong point kind".into());
        };
        if point.view != v
            || point.key != key
            || point.select != sel
            || point.document != h.oracle.point(&v, key, sel)
        {
            return Err(format!("point {key}/{sel:?} at {branch}@{cut} differs"));
        }
        report.points += 1;
        transcript.extend(encode(&point.document)?);
    }
    for q in [
        query(Select::Latest, None),
        query(Select::Effective(20), None),
        query(Select::Latest, Some("red")),
        query(Select::Effective(20), Some("Red")),
        query(Select::Latest, Some("red berry")),
        query(Select::All, Some("private")),
        Query {
            end: 3,
            ..query(Select::All, None)
        },
        Query {
            start: 8,
            end: 18,
            ..query(Select::Latest, Some("red"))
        },
    ] {
        let (hits, pages) = native(leader, &v, &q, None)?;
        if hits != h.oracle.page(&v, &q) {
            return Err(format!("paged results for {branch}@{cut} {q:?} differ"));
        }
        report.pages += pages;
        report.hits += hits.len();
        report.ranges += 1;
        transcript.extend(encode(&hits)?);
    }
    report.digest = sha(&transcript);
    Ok(report)
}

pub fn restored(leader: &Service, h: &History) -> Result<Vec<Exam>> {
    let mut exams = vec![];
    for branch in 0..3 {
        for at in [
            2, 8, 9, 10, 18, 19, 20, 21, 22, 23, 24, 28, 48, 72, 73, 78, 80,
        ] {
            if branch != 0 && at == 2 {
                continue;
            }
            exams.push(audit(leader, h, branch, at)?);
        }
    }
    Ok(exams)
}

#[derive(Serialize, Deserialize)]
pub struct Pinned {
    v: View,
    results: Vec<(Query, Vec<Hit>, Cursor)>,
    sub: Subscription,
    first: Vec<Delivery>,
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Resume {
    pub results: usize,
    pub initial: usize,
    pub following: usize,
    pub pages: usize,
    pub positions: Vec<u64>,
    pub saved_sha256: String,
}

impl Pinned {
    pub fn start(dir: &Path, leader: &Service) -> Result<String> {
        let v = view(leader, 0, 0, Some(8))?;
        let mut results = vec![];
        for q in [
            query(Select::Latest, None),
            query(Select::Latest, Some("red")),
        ] {
            let request = Read::Page(v.clone(), q.clone(), None, PAGE);
            let Answer::Hits(p) = checked(leader.read(0, request))? else {
                return Err("wrong first page".into());
            };
            if p.view != v || p.items.len() != PAGE {
                return Err("no bounded first page".into());
            }
            results.push((q, p.items, p.next.ok_or("missing continuation")?));
        }
        let mut sub = Subscription::new(0, v.clone());
        let held = sub.clone();
        let mut first = vec![];
        let blocked = sub.consume(leader, 0, PAGE, |items| {
            first = items.to_vec();
            Err("slow consumer".into())
        });
        if blocked != Err("slow consumer".into()) || sub != held || first.len() < 2 {
            return Err("backpressure lost the page".into());
        }
        sub.consume(leader, 0, PAGE, |items| {
            if items == first {
                Ok(())
            } else {
                Err("redelivery changed".into())
            }
        })?;
        if sub.drained() || sub.follow(v.clone()).is_ok() {
            return Err("unfinished page acknowledged".into());
        }
        let state = Self {
            v,
            results,
            sub,
            first,
        };
        write(&dir.join("subscriber.json"), &state)?;
        Ok(sha(&encode(&state)?))
    }

    pub fn resume(dir: &Path, leader: &Service, h: &History, digest: &str) -> Result<Resume> {
        let saved: Self = read(&dir.join("subscriber.json"))?;
        if sha(&encode(&saved)?) != digest {
            return Err("changed subscriber state".into());
        }
        let mut results = 0;
        for (q, mut first, cursor) in saved.results {
            let changed = Query {
                start: 1,
                ..q.clone()
            };
            if leader
                .read(
                    0,
                    Read::Page(saved.v.clone(), changed, Some(cursor.clone()), PAGE),
                )
                .is_ok()
            {
                return Err("cursor crossed selectors".into());
            }
            first.extend(native(leader, &saved.v, &q, Some(cursor))?.0);
            if first != h.oracle.page(&saved.v, &q) {
                return Err("old pinned result changed during handoff".into());
            }
            results += first.len();
        }
        let mut sub = saved.sub;
        let mut feed = saved.first;
        let (old, prior) = stream(leader, &mut sub)?;
        feed.extend(old);
        if feed != h.oracle.feed(&saved.v) {
            return Err("lost historical deliveries".into());
        }
        let count = feed.len();
        let live = view(leader, 0, 0, None)?;
        sub.follow(live.clone())?;
        let (new, pages) = stream(leader, &mut sub)?;
        feed.extend(new);
        if feed != h.oracle.feed(&live) {
            return Err("lost or repeated live delivery".into());
        }
        Ok(Resume {
            results,
            initial: count,
            following: feed.len() - count,
            pages: prior + pages,
            positions: feed.iter().map(|d| d.position).collect(),
            saved_sha256: digest.into(),
        })
    }
}

pub fn refused(leader: &Service, stale: &View) -> Result<()> {
    for r in [
        Read::Point(stale.clone(), 0, Select::Latest),
        Read::Feed(stale.clone(), None, PAGE),
        Read::Page(
            stale.clone(),
            query(Select::Latest, Some("red")),
            None,
            PAGE,
        ),
    ] {
        if leader.read(actor(stale.branch), r).is_ok() {
            return Err("stale policy released data".into());
        }
    }
    Ok(())
}

pub fn check_exclusion(leader: &Service, key: u8, edit: Edit) -> Result<()> {
    let v = view(leader, 0, 0, Some(24))?;
    let start = Instant::now();
    let Answer::Point(p) = checked(leader.read(0, Read::Point(v, key, Select::Latest)))? else {
        return Err("no redacted point".into());
    };
    if p.document.map(|d| d.edit) != Some(edit) {
        return Err(format!("redaction lost after {} ns", ns(start)));
    }
    Ok(())
}
