//! Two fixed immutable names per role; one bounded staging/retirement lane.
use super::*;
pub use selection::Selection;
use selection::{Marker, disk};
use stage::{Candidate, Ready};
use std::{
    os::unix::fs::MetadataExt,
    path::PathBuf,
    sync::{Mutex, RwLockReadGuard},
};

pub mod pair;
pub mod retire;
mod selection;
mod stage;
#[cfg(test)]
mod tests;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Schedule {
    Late,
    Early,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Edge {
    Built,
    Staged,
    Draining,
    Locked,
    Reading,
    Checked,
    Published,
    Serving,
    Collected,
}

pub struct Bill {
    pub donors: [usize; K],
    pub pack: usize,
    pub table: usize,
    pub root: usize,
    pub staged: [u64; 2],
    pub retired: usize,
}

struct Live {
    binding: Binding,
    selected: Selection,
    marker: Marker,
}

impl Live {
    fn check(&self, grant: &Grant) -> Result<()> {
        self.binding.check(grant)?;
        self.marker
            .check()
            .inspect_err(|_| self.binding.broken.store(true, Ordering::Release))
    }
}

pub struct Exchange {
    dir: PathBuf,
    live: RwLock<Option<Live>>,
    debt: Mutex<Vec<(usize, usize)>>,
    limit: usize,
    draining: AtomicBool,
}

pub struct Lease<'a> {
    locked: RwLockReadGuard<'a, Option<Live>>,
    grant: Grant,
}

impl Lease<'_> {
    fn state(&self) -> Result<&Live> {
        let state = self.locked.as_ref().ok_or(Failure::Unavailable)?;
        state.check(&self.grant)?;
        Ok(state)
    }
    pub fn point(&self, key: u8, through: u64, sel: Select, access: Access) -> Result<Routed> {
        let live = self.state()?;
        let result = live.binding.chain.resolve(key, through, sel, access);
        live.check(&self.grant)?;
        if matches!(result, Err(Failure::Corrupt | Failure::Unavailable)) {
            live.binding.broken.store(true, Ordering::Release);
        }
        result
    }
}

impl PinSet<'_> {
    /// Recovery always requires the externally expected selection and full acquisition.
    pub fn exchange(
        &self,
        dir: &Path,
        expected: &Selection,
        adaptive: bool,
    ) -> Result<(Exchange, Grant)> {
        self.open_exchange(dir, expected, adaptive, true)
    }

    fn open_exchange(
        &self,
        dir: &Path,
        expected: &Selection,
        adaptive: bool,
        direct: bool,
    ) -> Result<(Exchange, Grant)> {
        self.open_bounded(dir, expected, adaptive, direct, 1)
    }

    fn open_bounded(
        &self,
        dir: &Path,
        expected: &Selection,
        adaptive: bool,
        direct: bool,
        limit: usize,
    ) -> Result<(Exchange, Grant)> {
        expected.validate(self)?;
        let dir = disk(std::path::absolute(dir))?;
        require(disk(dir.canonicalize())? == dir && disk(dir.metadata())?.mode() & 0o022 == 0)?;
        let marker = Marker::open(&dir, expected)?;
        let mut alarm = Alarm::arm(&dir.join("slots"), &[], direct)?;
        let masks = expected.masks.clone();
        for (i, &mask) in masks.iter().enumerate() {
            alarm.include(alarm.standby(i, expected.banks[i], mask)?)?;
        }
        let chain = self.open_at(&masks, adaptive, direct, |i| {
            Location::bank(&alarm.path, i, expected.banks[i])
        })?;
        let debt = Mutex::new(selection::pending(&dir, expected, limit)?);
        let generation = Arc::new(());
        let grant = Grant(generation.clone());
        let binding = Binding {
            chain,
            alarm,
            domain: self.domain,
            epoch: self.epoch,
            masks,
            direct,
            generation,
            paused: false,
            broken: AtomicBool::new(false),
            observations: AtomicU64::new(0),
        };
        let state = Live {
            binding,
            selected: expected.clone(),
            marker,
        };
        state.check(&grant)?;
        Ok((
            Exchange {
                dir,
                live: RwLock::new(Some(state)),
                debt,
                limit,
                draining: AtomicBool::new(false),
            },
            grant,
        ))
    }
}

struct Drain<'a>(&'a AtomicBool);
impl Drop for Drain<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn signal(hook: &mut impl FnMut(Edge) -> bool, edge: Edge) -> Result<()> {
    if !hook(edge) {
        return Err(Failure::Unavailable);
    }
    Ok(())
}

impl Exchange {
    pub fn lease(&self, g: &Grant) -> Result<Lease<'_>> {
        if self.draining.load(Ordering::Acquire) {
            return Err(Failure::Stale);
        }
        let locked = self.live.read().map_err(|_| Failure::Unavailable)?;
        if self.draining.load(Ordering::Acquire) {
            return Err(Failure::Stale);
        }
        let lease = Lease {
            locked,
            grant: g.clone(),
        };
        lease.state()?;
        Ok(lease)
    }

    pub fn identity(&self, g: &Grant, i: usize, r: usize) -> Result<[u64; 2]> {
        let lease = self.lease(g)?;
        let s = lease.state()?;
        let holder = s
            .binding
            .chain
            .volumes
            .get(i)
            .and_then(|v| v.packs.iter().find(|p| p.role == r))
            .ok_or(Failure::Invalid)?;
        holder.check()?;
        holder.identity()
    }

    pub fn rotate(&self, g: &Grant) -> Result<Grant> {
        let mut guard = self.live.write().map_err(|_| Failure::Unavailable)?;
        let s = guard.as_mut().ok_or(Failure::Unavailable)?;
        s.check(g)?;
        s.binding.generation = Arc::new(());
        Ok(Grant(s.binding.generation.clone()))
    }

    pub fn collect(&self, g: &Grant) -> Result<usize> {
        let mut debt = self.debt.try_lock().map_err(|_| Failure::Unavailable)?;
        let lease = self.lease(g)?;
        let s = lease.state()?;
        let mut count = 0;
        while let Some(&(i, r)) = debt.last() {
            count += selection::discard(&self.dir, &s.selected, i, r)?;
            s.check(g)?;
            debt.pop();
        }
        Ok(count)
    }

    /// Hooks expose the trial's cut points. A false return simulates interruption.
    pub fn repair(
        &self,
        g: &Grant,
        i: usize,
        r: usize,
        schedule: Schedule,
        hook: impl FnMut(Edge) -> bool,
    ) -> Result<(Grant, Bill)> {
        self.publish(g, i, r, schedule, hook, |_| {})
    }

    /// Publish the new grant before reclaiming the old files. Cleanup can still fail.
    pub fn publish(
        &self,
        g: &Grant,
        i: usize,
        r: usize,
        schedule: Schedule,
        mut hook: impl FnMut(Edge) -> bool,
        serve: impl FnOnce(&Grant),
    ) -> Result<(Grant, Bill)> {
        let mut debt = self.debt.try_lock().map_err(|_| Failure::Unavailable)?;
        if !debt.is_empty() {
            return Err(Failure::Unavailable);
        }
        let plan = {
            let lease = self.lease(g)?;
            let s = lease.state()?;
            let plan = Candidate::rebuild(s, i, r);
            s.check(g)?;
            if matches!(plan, Err(Failure::Corrupt | Failure::Unavailable)) {
                s.binding.broken.store(true, Ordering::Release);
            }
            plan?
        };
        signal(&mut hook, Edge::Built)?;
        debt.push((i, r));
        let staged = plan.stage(&self.dir)?;
        signal(&mut hook, Edge::Staged)?;
        let early = if schedule == Schedule::Early {
            let lease = self.lease(g)?;
            let s = lease.state()?;
            let ready = staged.verify(s, &mut hook)?;
            s.check(g)?;
            Some(ready)
        } else {
            None
        };
        self.draining.store(true, Ordering::Release);
        let drain = Drain(&self.draining);
        signal(&mut hook, Edge::Draining)?;
        let mut guard = self.live.write().map_err(|_| Failure::Unavailable)?;
        let s = guard.as_mut().ok_or(Failure::Unavailable)?;
        s.check(g)?;
        signal(&mut hook, Edge::Locked)?;
        let ready = match early {
            Some(v) => v,
            None => staged.verify(s, &mut hook)?,
        };
        ready.check()?;
        s.check(g)?;
        staged.next.check_pending(&self.dir)?;
        // Past rename, an ambiguous outcome needs external selection and full reopen.
        let mut selected = guard.take().ok_or(Failure::Unavailable)?;
        selected.marker = Marker::publish(&self.dir, &staged.next)?;
        signal(&mut hook, Edge::Published)?;
        let retired = selected.install(i, r, ready, &staged.next)?;
        let old = selected.selected.role(&selected.binding.alarm.path, i, r);
        selected.selected = staged.next;
        let fresh = selected.issue()?;
        *guard = Some(selected);
        drop(guard);
        drop(drain);
        signal(&mut hook, Edge::Serving)?;
        serve(&fresh);
        drop(retired);
        let mut bill = staged.bill;
        bill.retired = selection::remove(&old, r)?;
        debt.clear();
        signal(&mut hook, Edge::Collected)?;
        Ok((fresh, bill))
    }
}

struct Retired {
    _watch: alarm::Watch,
    _pack: Option<Holder>,
    _index: Option<Holder>,
}

impl Live {
    fn install(&mut self, i: usize, r: usize, ready: Ready, next: &Selection) -> Result<Retired> {
        ready.check()?;
        let s = &mut self.binding;
        let old_watch = s.alarm.select(i, ready.watch)?;
        let v = &mut s.chain.volumes[i];
        let old_pack = match v.packs.binary_search_by_key(&r, |p| p.role) {
            Ok(j) => Some(std::mem::replace(&mut v.packs[j], ready.pack)),
            Err(j) => {
                v.packs.insert(j, ready.pack);
                None
            }
        };
        let copy = next.masks[i].trailing_ones() as usize;
        let old_index = if copy == r {
            Some(std::mem::replace(
                &mut v.index,
                ready.keys.ok_or(Failure::Corrupt)?,
            ))
        } else {
            None
        };
        require(v.index.role == copy)?;
        s.masks[i] = next.masks[i];
        v.alignment = ready.alignment;
        v.check()?;
        Ok(Retired {
            _watch: old_watch,
            _pack: old_pack,
            _index: old_index,
        })
    }

    fn issue(&mut self) -> Result<Grant> {
        self.binding.generation = Arc::new(());
        let grant = Grant(self.binding.generation.clone());
        self.check(&grant)?;
        Ok(grant)
    }
}
