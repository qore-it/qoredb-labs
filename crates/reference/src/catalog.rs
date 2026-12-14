//! Publish replacement projections only after catching up to the current authorized cut.
use crate::{
    Result,
    mirror::{Mirror, SPLIT_AFTER},
    view,
};
use qoredb::{
    CompressionPolicy,
    handoff::branches::{Hit, Point, Query, Select, View},
    quorum::{Leader, Network},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
    thread::{self, JoinHandle},
    time::Instant,
};

pub type StoragePolicy = Arc<dyn CompressionPolicy + Send + Sync>;

struct Build {
    work: Option<JoinHandle<Result<(Mirror, u64)>>>,
    generation: u64,
    cut: u64,
}

impl Build {
    fn finish(&mut self) -> Result<(Mirror, u64)> {
        self.work
            .take()
            .ok_or("builder already joined")?
            .join()
            .map_err(|_| "builder panicked")?
    }
}

impl Drop for Build {
    fn drop(&mut self) {
        if let Some(job) = self.work.take() {
            let _ = job.join();
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    schema: u8,
    pub actor: u32,
    pub view: View,
    pub generation: u64,
    pub format: u8,
}

pub struct Catalog {
    root: PathBuf,
    active: Mirror,
    selected: Selection,
    pending: Option<Build>,
    retired: Vec<Value>,
    splits: Vec<Value>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Continuation {
    actor: u32,
    view: View,
    query: Query,
    offset: usize,
}

pub struct Results {
    pub view: View,
    pub query: Query,
    pub hits: Vec<Hit>,
    pub next: Option<Continuation>,
}

fn path(root: &Path, n: u64) -> PathBuf {
    root.join(format!("g{n}"))
}
fn read(root: &Path) -> Result<Selection> {
    if fs::metadata(root.join("ACTIVE"))
        .map_err(|e| e.to_string())?
        .len()
        > 4096
    {
        return Err("oversized selection".into());
    }
    let data = fs::read(root.join("ACTIVE")).map_err(|e| e.to_string())?;
    serde_json::from_slice(&data).map_err(|e| e.to_string())
}

fn publish(root: &Path, entry: &Selection) -> Result<()> {
    let stage = root.join(format!(
        "activating-{}-{}",
        entry.generation, entry.view.cut.through
    ));
    let bytes = serde_json::to_vec(entry).map_err(|e| e.to_string())?;
    let mut file = File::create_new(&stage).map_err(|e| e.to_string())?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())?;
    drop(file);
    fs::rename(stage, root.join("ACTIVE")).map_err(|e| e.to_string())?;
    File::open(root)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())
}

fn fresh(root: &Path, after: u64) -> Result<u64> {
    let mut n = after;
    loop {
        n = n.checked_add(1).ok_or("exhausted generation")?;
        if !path(root, n).try_exists().map_err(|e| e.to_string())? {
            return Ok(n);
        }
    }
}

impl Catalog {
    pub fn create<N: Network>(
        root: &Path,
        leader: &Leader<N>,
        actor: u32,
        branch: u32,
        policy: &dyn CompressionPolicy,
    ) -> Result<Self> {
        let target = view(leader, actor, branch, None)?;
        fs::create_dir(root).map_err(|e| e.to_string())?;
        let active = Mirror::create(&path(root, 1), leader, actor, &target, 1, policy)?;
        active.verify(leader)?;
        let selected = Selection {
            schema: 1,
            actor,
            view: target,
            generation: 1,
            format: 1,
        };
        publish(root, &selected)?;
        Ok(Self {
            root: root.into(),
            active,
            selected,
            pending: None,
            retired: vec![],
            splits: vec![],
        })
    }

    /// A sealed directory is not authority. A supervisor supplies its last selected fence.
    pub fn open<N: Network>(root: &Path, leader: &Leader<N>, expected: &Selection) -> Result<Self> {
        let selected = read(root)?;
        if &selected != expected
            || selected.schema != 1
            || selected.generation == 0
            || !matches!(selected.format, 1 | 2)
        {
            return Err("unselected, stale or incompatible branch generation".into());
        }
        let active = Mirror::open(&path(root, selected.generation), leader, selected.actor)?;
        if active.view() != &selected.view || active.format() != selected.format {
            return Err("projection coverage changed".into());
        }
        active.verify(leader)?;
        Ok(Self {
            root: root.into(),
            active,
            selected,
            pending: None,
            retired: vec![],
            splits: vec![],
        })
    }

    pub fn selection(&self) -> &Selection {
        &self.selected
    }
    /// Rebuild unavailable material from the authorized feed; never trust a loose candidate.
    pub fn recover<N: Network>(
        root: &Path,
        leader: &Leader<N>,
        expected: &Selection,
        policy: &dyn CompressionPolicy,
    ) -> Result<Self> {
        if expected.schema != 1
            || !matches!(expected.format, 1 | 2)
            || expected.generation == 0
            || read(root)? != *expected
        {
            return Err("untrusted repair request".into());
        }
        let old = &expected.view;
        let actor = expected.actor;
        let before = view(leader, actor, old.branch, Some(old.cut.through))?;
        if before.cut != old.cut || before.policy < old.policy {
            return Err("wrong history for repair".into());
        }
        let now = view(leader, actor, old.branch, None)?;
        let generation = fresh(root, expected.generation)?;
        let active = Mirror::create(
            &path(root, generation),
            leader,
            actor,
            &now,
            expected.format,
            policy,
        )?;
        active.verify(leader)?;
        if read(root)? != *expected {
            return Err("selection moved during repair".into());
        }
        let selected = Selection {
            generation,
            view: now,
            ..expected.clone()
        };
        publish(root, &selected)?;
        Ok(Self {
            root: root.into(),
            active,
            selected,
            pending: None,
            retired: vec![],
            splits: vec![],
        })
    }
    pub fn staging(&self) -> bool {
        self.pending.is_some()
    }
    pub fn stats(&self) -> Result<Value> {
        Ok(
            serde_json::json!({"selected":self.selected,"active":self.active.stats()?,
            "staging":self.pending.as_ref().map(|p|p.cut),"retired":self.retired,"splits":self.splits}),
        )
    }

    fn check(&self) -> Result<()> {
        if self.active.view() != &self.selected.view || read(&self.root)? != self.selected {
            return Err("unavailable selected projection".into());
        }
        Ok(())
    }

    fn next_generation(&self) -> Result<u64> {
        fresh(&self.root, self.selected.generation)
    }

    /// One owner serializes publications. A staged split stays invisible for at least one turn.
    pub fn refresh<N: Network>(&mut self, leader: &Leader<N>, policy: StoragePolicy) -> Result<()> {
        self.check()?;
        let actor = self.selected.actor;
        let target = view(leader, actor, self.selected.view.branch, None)?;
        if target.cut.domain != self.selected.view.cut.domain
            || target.cut.through < self.selected.view.cut.through
        {
            return Err("wrong authority lineage".into());
        }
        let revision = target.policy != self.selected.view.policy;
        if revision || self.pending.is_some() {
            let mut pending = None;
            if let Some(mut job) = self.pending.take() {
                let (built, build_ns) = job.finish()?;
                self.splits.push(
                    serde_json::json!({"snapshot":job.cut,"catch_up":target.cut.through,
                    "generation":job.generation,"build_ns":build_ns,"withdrawn":revision}),
                );
                if !revision {
                    pending = Some((job.generation, built));
                } else {
                    self.retired.push(built.stats()?);
                }
            }
            let (generation, mut replacement) = if let Some((g, m)) = pending {
                (g, m)
            } else {
                let generation = self.next_generation()?;
                (
                    generation,
                    Mirror::create(
                        &path(&self.root, generation),
                        leader,
                        actor,
                        &target,
                        self.selected.format,
                        policy.as_ref(),
                    )?,
                )
            };
            if replacement.view() != &target {
                replacement.advance(leader, &target, policy.as_ref())?;
            }
            if replacement.view() != &target {
                return Err("uncovered replacement".into());
            }
            replacement.verify(leader)?;
            let old = self.active.stats()?;
            self.check()?;
            let next = Selection {
                schema: 1,
                actor,
                view: target,
                generation,
                format: replacement.format(),
            };
            publish(&self.root, &next)?;
            self.retired.push(old);
            self.active = replacement;
            self.selected = next;
        } else if self.selected.view != target {
            self.active.advance(leader, &target, policy.as_ref())?;
            let mut next = self.selected.clone();
            next.view = target;
            if self.active.view() != &next.view {
                return Err("incomplete catch-up".into());
            }
            publish(&self.root, &next)?;
            self.selected = next;
        }
        if self.selected.format == 1 && self.active.len() >= SPLIT_AFTER {
            let generation = self.next_generation()?;
            let dir = path(&self.root, generation);
            let snapshot = self.selected.view.clone();
            let cut = snapshot.cut.through;
            let mut feed = crate::stream::Subscription::new(actor, snapshot.clone());
            let mut input = vec![];
            while !feed.drained() {
                feed.consume(leader, actor, 16, |items| {
                    if input.len() + items.len() > 256 {
                        return Err("split exceeds local builder bound".into());
                    }
                    input.extend_from_slice(items);
                    Ok(())
                })?;
            }
            let work = thread::Builder::new()
                .name("branch-split".into())
                .spawn(move || {
                    let start = Instant::now();
                    let m = crate::mirror::assemble(&dir, actor, snapshot, input, policy.as_ref())?;
                    Ok((
                        m,
                        u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX),
                    ))
                })
                .map_err(|e| e.to_string())?;
            self.pending = Some(Build {
                work: Some(work),
                generation,
                cut,
            });
        }
        Ok(())
    }

    pub fn verify<N: Network>(&self, leader: &Leader<N>) -> Result<()> {
        self.check()?;
        self.active.verify(leader)
    }

    pub fn point<N: Network>(
        &self,
        leader: &Leader<N>,
        actor: u32,
        v: &View,
        key: u8,
        sel: Select,
    ) -> Result<Point> {
        self.check()?;
        self.active.point(leader, actor, v, key, sel)
    }

    pub fn page<N: Network>(
        &self,
        leader: &Leader<N>,
        actor: u32,
        v: &View,
        q: &Query,
        cursor: Option<Continuation>,
        limit: usize,
    ) -> Result<Results> {
        self.check()?;
        if !(1..=64).contains(&limit)
            || cursor
                .as_ref()
                .is_some_and(|c| c.actor != actor || c.view != *v || c.query != *q)
        {
            return Err("changed page context or invalid limit".into());
        }
        let start = cursor.map_or(0, |c| c.offset);
        let candidates = self.active.hits(leader, actor, v, q)?;
        if start > candidates.len() {
            return Err("lost indexed results".into());
        }
        let stop = (start + limit).min(candidates.len());
        let next = (stop < candidates.len()).then(|| Continuation {
            actor,
            view: v.clone(),
            query: q.clone(),
            offset: stop,
        });
        Ok(Results {
            view: v.clone(),
            query: q.clone(),
            hits: candidates[start..stop].to_vec(),
            next,
        })
    }
}
