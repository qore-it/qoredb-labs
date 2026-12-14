use crate::{
    Result, encode, mkdir, ns,
    policy::Policy,
    queries::{self, PAGE},
    script::{self, History, actor},
    sha,
};
use qoredb::{
    handoff::branches::{Hit, Query, Select, View},
    quorum::{Answer, Read},
};
use qoredb_reference::{
    catalog::{Catalog, Continuation, Selection},
    checked,
    local::Service,
    view,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

#[derive(Serialize)]
pub struct Visit {
    pub branch: u32,
    pub position: u64,
    pub through: u64,
    pub refresh_ns: u64,
    pub read_ns: u64,
    pub pages: u64,
    pub answers: String,
}

struct Pinned {
    scope: View,
    first: Vec<Hit>,
    continuation: Continuation,
    old: Selection,
}

pub struct Routes {
    stores: Vec<Catalog>,
    policy: Arc<Policy>,
    root: PathBuf,
    held: Option<Pinned>,
    pub visits: Vec<Visit>,
    pub controls: Vec<&'static str>,
    pub generations: Vec<Value>,
}

fn scan(
    db: &Catalog,
    l: &Service,
    a: u32,
    v: &View,
    q: &Query,
    mut next: Option<Continuation>,
) -> Result<(Vec<Hit>, u64)> {
    let mut hits = vec![];
    let mut pages = 0;
    loop {
        let slice = db.page(l, a, v, q, next, PAGE)?;
        if slice.view != *v || slice.query != *q || slice.hits.len() > PAGE || pages >= 512 {
            return Err("invalid mirror result context".into());
        }
        pages += 1;
        hits.extend(slice.hits);
        next = slice.next;
        if next.is_none() {
            return Ok((hits, pages));
        }
    }
}

impl Routes {
    pub fn start(root: &Path, l: &Service, policy: Arc<Policy>, project: bool) -> Result<Self> {
        let mut stores = vec![];
        if project {
            mkdir(root)?;
            for b in 0..3 {
                stores.push(Catalog::create(
                    &root.join(b.to_string()),
                    l,
                    actor(b),
                    b,
                    policy.as_ref(),
                )?);
            }
        }
        let mut s = Self {
            stores,
            policy,
            root: root.into(),
            held: None,
            visits: vec![],
            controls: vec![],
            generations: vec![],
        };
        if let Some(first) = s.stores.first() {
            let scope = first.selection().view.clone();
            let q = queries::query(Select::Latest, None);
            let page = first.page(l, 0, &scope, &q, None, PAGE)?;
            let continuation = page.next.ok_or("no pending branch page")?;
            if first
                .page(
                    l,
                    0,
                    &scope,
                    &queries::query(Select::Oldest, None),
                    Some(continuation.clone()),
                    PAGE,
                )
                .is_ok()
            {
                return Err("changed selector resumed a page".into());
            }
            s.held = Some(Pinned {
                scope,
                first: page.hits,
                continuation,
                old: first.selection().clone(),
            });
            s.controls.push("changed_selector");
        }
        Ok(s)
    }

    pub fn hold_policy(&mut self, l: &Service, branch: u32) -> Result<()> {
        if let Some(store) = self.stores.get(branch as usize) {
            let old = store.selection().view.clone();
            if store
                .point(l, actor(branch), &old, 0, Select::Latest)
                .is_ok()
                || store
                    .page(
                        l,
                        actor(branch),
                        &old,
                        &queries::query(Select::Latest, Some("red")),
                        None,
                        PAGE,
                    )
                    .is_ok()
            {
                return Err("obsolete materialization released a result".into());
            }
            self.controls.push(if branch == 0 {
                "old_policy"
            } else {
                "withdrawn_branch"
            });
        }
        Ok(())
    }

    pub fn maintain(&mut self, l: &Service, branches: &[u32]) -> Result<u64> {
        if self.stores.is_empty() {
            return Ok(0);
        }
        let begin = Instant::now();
        for &branch in branches {
            let active = &mut self.stores[branch as usize];
            let old = active.selection().clone();
            let at = view(l, actor(branch), branch, None)?;
            if old.view.cut.through < at.cut.through
                && active
                    .point(l, actor(branch), &at, 0, Select::Latest)
                    .is_ok()
            {
                return Err("projection filled a coverage hole".into());
            }
            active.refresh(l, self.policy.clone())?;
            if active.selection().view != at {
                return Err("refresh served a stale cut".into());
            }
            if active.staging() || active.selection().generation != old.generation {
                self.generations.push(json!({"before":old,"now":active.selection(),"branch":branch,"staged":active.staging()}));
            }
        }
        Ok(ns(begin))
    }

    pub fn compare(&mut self, l: &Service, h: &History, v: &View, refresh_ns: u64) -> Result<u64> {
        let a = actor(v.branch);
        let store = self.stores.get(v.branch as usize);
        let mut transcript = vec![];
        let mut pages = 0;
        let mut read_ns = 0;
        for (key, sel) in [
            (0, Select::Latest),
            (0, Select::Effective(20)),
            (0, Select::Oldest),
            (0, script::exact(6)),
            (9, Select::Latest),
            (8, Select::Latest),
            (31, Select::Latest),
            (230, Select::Latest),
        ] {
            let start = Instant::now();
            let point = if let Some(db) = store {
                db.point(l, a, v, key, sel)?
            } else {
                let Answer::Point(p) = checked(l.read(a, Read::Point(v.clone(), key, sel)))? else {
                    return Err("expected quorum point".into());
                };
                p
            };
            read_ns += ns(start);
            if point.view != *v
                || point.key != key
                || point.select != sel
                || point.document != h.oracle.point(v, key, sel)
            {
                return Err(format!(
                    "incorrect routed point {key}/{sel:?} on {}@{}",
                    v.branch, v.cut.through
                ));
            }
            transcript.extend(encode(&point.document)?);
        }
        for q in [
            queries::query(Select::Latest, Some("red")),
            queries::query(Select::Effective(20), Some("red")),
            queries::query(Select::Effective(20), None),
            Query {
                end: 2,
                ..queries::query(Select::All, None)
            },
        ] {
            let start = Instant::now();
            let (hits, n) = if let Some(db) = store {
                scan(db, l, a, v, &q, None)?
            } else {
                queries::native(l, v, &q, None)?
            };
            read_ns += ns(start);
            if hits != h.oracle.page(v, &q) {
                return Err(format!(
                    "incorrect routed page {q:?} on {}@{}",
                    v.branch, v.cut.through
                ));
            }
            transcript.extend(encode(&hits)?);
            pages += n;
        }
        self.visits.push(Visit {
            branch: v.branch,
            position: v.cut.through,
            through: l.head().slot,
            refresh_ns,
            read_ns,
            pages,
            answers: sha(&transcript),
        });
        Ok(read_ns)
    }

    pub fn finish_split(&mut self, l: &Service, h: &History) -> Result<()> {
        if let Some(pin) = self.held.take() {
            let c = &self.stores[0];
            if c.selection().format != 2
                || c.selection().generation <= pin.old.generation
                || Catalog::open(&self.root.join("0"), l, &pin.old).is_ok()
            {
                return Err("split did not fence old publication".into());
            }
            let mut results = pin.first;
            let q = queries::query(Select::Latest, None);
            results.extend(scan(c, l, 0, &pin.scope, &q, Some(pin.continuation))?.0);
            if results != h.oracle.page(&pin.scope, &q) {
                return Err("pinned result changed across physical split".into());
            }
            let wrong = view(l, 7, 1, None)?;
            if c.point(l, 7, &pin.scope, 0, Select::Latest).is_ok()
                || c.point(l, 0, &wrong, 0, Select::Latest).is_ok()
            {
                return Err("leaked private row".into());
            }
            self.controls.extend([
                "previous_generation",
                "cross_actor",
                "cross_branch",
                "pinned_resume",
            ]);
        }
        Ok(())
    }

    pub fn mixed(&mut self, l: &Service, h: &History, group: u64) -> Result<u64> {
        if group == 6 {
            self.policy.shift();
        }
        let time = self.maintain(l, &[0, 1, 2])?;
        if group == 0 {
            self.finish_split(l, h)?;
        }
        let branch = if group % 3 == 2 {
            1 + (group % 2) as u32
        } else {
            0
        };
        self.compare(l, h, &view(l, actor(branch), branch, None)?, time)
    }

    pub fn verify(&self, l: &Service) -> Result<Vec<Value>> {
        self.stores
            .iter()
            .map(|s| {
                s.verify(l)?;
                s.stats()
            })
            .collect()
    }

    pub fn reopen(&mut self, l: &Service) -> Result<()> {
        let pins: Vec<_> = self
            .stores
            .drain(..)
            .map(|s| s.selection().clone())
            .collect();
        for pin in pins {
            let dir = self.root.join(pin.view.branch.to_string());
            self.stores.push(Catalog::open(&dir, l, &pin)?);
        }
        Ok(())
    }
}
