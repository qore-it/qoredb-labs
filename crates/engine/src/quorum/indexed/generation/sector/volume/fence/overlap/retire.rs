//! A bounded owner for displaced files, independent of reader grant lifetimes.
use super::*;
use claim::Claim;
use pair::Pair;
use std::sync::MutexGuard;

mod claim;
#[cfg(test)]
mod tests;

type Target = (usize, usize);

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Admission {
    Combined,
    Split,
    Pool,
}

impl Admission {
    fn slots(self) -> usize {
        match self {
            Self::Combined => 2,
            Self::Split | Self::Pool => 3,
        }
    }

    fn claims(self) -> usize {
        match self {
            Self::Combined | Self::Split => 2,
            Self::Pool => 3,
        }
    }
}

#[derive(Clone)]
pub struct Ticket<const N: usize = 2> {
    id: Arc<()>,
    epoch: Arc<()>,
    bill: Charge<N>,
}

#[derive(Copy, Clone)]
pub struct Charge<const N: usize = 2> {
    pub packs: [[u64; 2]; N],
    pub files: usize,
    pub bytes: u64,
    pub depth: usize,
}

impl<const N: usize> Ticket<N> {
    pub fn charge(&self) -> Charge<N> {
        self.bill
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Phase {
    Claimed,
    Released,
    Unlinked,
    Synced,
}

struct Job {
    retained: Vec<Retired>,
    files: Vec<Claim>,
}

struct Entry {
    id: Arc<()>,
    epoch: Arc<()>,
    targets: Vec<Target>,
    job: Option<Job>,
    failed: bool,
}

pub struct Station {
    owner: Exchange,
    admission: Admission,
    epoch: RwLock<Arc<()>>,
    queue: Mutex<Vec<Entry>>,
}

pub struct Work<'a> {
    station: &'a Station,
    pair: Pair<'a>,
    targets: [Target; 2],
}

pub struct Subsets<'a>(Work<'a>);

impl PinSet<'_> {
    pub fn retiring(&self, dir: &Path, expected: &Selection) -> Result<(Station, Grant)> {
        self.admitting(dir, expected, Admission::Combined)
    }

    pub fn admitting(
        &self,
        dir: &Path,
        expected: &Selection,
        admission: Admission,
    ) -> Result<(Station, Grant)> {
        self.open_station(dir, expected, admission, true)
    }

    fn open_station(
        &self,
        dir: &Path,
        expected: &Selection,
        admission: Admission,
        direct: bool,
    ) -> Result<(Station, Grant)> {
        let (owner, g) = self.open_bounded(dir, expected, true, direct, 2 * admission.slots())?;
        let station = Station {
            owner,
            admission,
            epoch: RwLock::new(Arc::new(())),
            queue: Mutex::new(Vec::with_capacity(admission.claims())),
        };
        Ok((station, g))
    }
}

impl Station {
    fn queue(&self) -> Result<MutexGuard<'_, Vec<Entry>>> {
        self.queue.lock().map_err(|_| Failure::Unavailable)
    }

    pub fn lease(&self, g: &Grant) -> Result<Lease<'_>> {
        self.owner.lease(g)
    }
    pub fn identity(&self, g: &Grant, i: usize, r: usize) -> Result<[u64; 2]> {
        self.owner.identity(g, i, r)
    }
    pub fn outstanding(&self) -> Result<usize> {
        Ok(self.queue()?.len())
    }

    fn room(&self, targets: &[Target], limit: usize) -> Result<()> {
        let epoch = self.epoch.read().map_err(|_| Failure::Unavailable)?;
        let entries = self.queue()?;
        if entries.len() >= limit
            || entries.iter().any(|e| {
                e.failed
                    || !Arc::ptr_eq(&epoch, &e.epoch)
                    || targets.iter().any(|t| e.targets.contains(t))
            })
        {
            return Err(Failure::Unavailable);
        }
        Ok(())
    }

    pub fn reserve(&self, g: &Grant, targets: [Target; 2]) -> Result<Work<'_>> {
        if targets[0].0 == targets[1].0 {
            return Err(Failure::Invalid);
        }
        let pair = self.owner.reserve(g, targets)?;
        self.room(&targets, self.admission.slots())?;
        let lease = self.lease(g)?;
        let live = lease.state()?;
        for (i, r) in targets {
            if live.selected.masks[i] & (1 << r) != 0 {
                return Err(Failure::Invalid);
            }
        }
        Ok(Work {
            station: self,
            pair,
            targets,
        })
    }

    /// Two singleton cuts need two independently payable cleanup jobs.
    pub fn reserve_subsets(&self, g: &Grant, targets: [Target; 2]) -> Result<Subsets<'_>> {
        if self.admission != Admission::Pool {
            return Err(Failure::Invalid);
        }
        let work = self.reserve(g, targets)?;
        self.room(&targets, self.admission.claims() - 1)?;
        Ok(Subsets(work))
    }

    /// Explicit revocation, unlike an unrelated cut, also invalidates cleanup authority.
    pub fn revoke(&self, g: &Grant) -> Result<Grant> {
        let _writer = self
            .owner
            .debt
            .try_lock()
            .map_err(|_| Failure::Unavailable)?;
        let mut epoch = self.epoch.write().map_err(|_| Failure::Unavailable)?;
        let fresh = self.owner.rotate(g)?;
        *epoch = Arc::new(());
        Ok(fresh)
    }

    pub fn recover(&self, g: &Grant) -> Result<usize> {
        let entries = self.queue()?;
        if !entries.is_empty() {
            return Err(Failure::Unavailable);
        }
        self.owner.collect(g)
    }

    fn authorized<const N: usize>(&self, t: &Ticket<N>) -> Result<RwLockReadGuard<'_, Arc<()>>> {
        let epoch = self.epoch.read().map_err(|_| Failure::Unavailable)?;
        if !Arc::ptr_eq(&epoch, &t.epoch) {
            return Err(Failure::Stale);
        }
        Ok(epoch)
    }

    fn inactive(&self, c: &Claim) -> Result<()> {
        let locked = self.owner.live.read().map_err(|_| Failure::Unavailable)?;
        let s = locked.as_ref().ok_or(Failure::Unavailable)?;
        if s.binding.paused
            || s.binding.broken.load(Ordering::Acquire)
            || s.selected.role(&s.binding.alarm.path, c.volume, c.role) == c.path
        {
            return Err(Failure::Stale);
        }
        s.marker.check()?;
        s.binding.alarm.check()
    }

    /// The entry continues to exclude reuse while the worker owns its payload.
    pub fn reap<const N: usize>(
        &self,
        ticket: &Ticket<N>,
        mut observe: impl FnMut(Phase) -> bool,
    ) -> Result<usize> {
        let job = {
            let _epoch = self.authorized(ticket)?;
            let mut queue = self.queue()?;
            let entry = queue
                .iter_mut()
                .find(|x| Arc::ptr_eq(&x.id, &ticket.id))
                .ok_or(Failure::Stale)?;
            entry.job.take().ok_or(Failure::Unavailable)?
        };
        let result = self.settle(ticket, job, &mut observe);
        let _epoch = self.authorized(ticket)?;
        let mut queue = self.queue()?;
        let index = queue
            .iter()
            .position(|x| Arc::ptr_eq(&x.id, &ticket.id))
            .ok_or(Failure::Stale)?;
        if result.is_ok() {
            queue.swap_remove(index);
        } else {
            queue[index].failed = true;
        }
        result
    }

    fn settle<const N: usize>(
        &self,
        t: &Ticket<N>,
        job: Job,
        observe: &mut impl FnMut(Phase) -> bool,
    ) -> Result<usize> {
        let mut phase = |event| {
            if observe(event) {
                Ok(())
            } else {
                Err(Failure::Unavailable)
            }
        };
        phase(Phase::Claimed)?;
        drop(job.retained);
        phase(Phase::Released)?;
        for c in &job.files {
            self.inactive(c)?;
            c.validate()?;
        }
        let mut removed = 0;
        for c in &job.files {
            for j in 0..c.count() {
                {
                    let _epoch = self.authorized(t)?;
                    self.inactive(c)?;
                    c.unlink(j)?;
                }
                removed += 1;
                phase(Phase::Unlinked)?;
            }
            c.sync()?;
        }
        phase(Phase::Synced)?;
        Ok(removed)
    }
}

impl Work<'_> {
    pub fn prepare(&self, index: usize, hook: impl FnMut(Edge) -> bool) -> Result<Bill> {
        self.pair.prepare(index, hook)
    }

    pub fn publish(
        &self,
        hook: impl FnMut(Edge) -> bool,
        serve: impl FnOnce(&Grant),
    ) -> Result<(Grant, Ticket)> {
        self.commit(3, self.targets, hook, serve)
    }

    fn commit<const N: usize>(
        &self,
        mask: u8,
        selected: [Target; N],
        mut hook: impl FnMut(Edge) -> bool,
        serve: impl FnOnce(&Grant),
    ) -> Result<(Grant, Ticket<N>)> {
        let s = self.station;
        // Pair holds the sole writer reservation. No other job can consume this space.
        s.room(&selected, s.admission.claims())?;
        let first: [Claim; N] = {
            let lease = self.pair.current()?;
            let live = lease.state()?;
            let files = selected
                .into_iter()
                .map(|t| Claim::capture(live, t))
                .collect::<Result<Vec<_>>>()?;
            lease.state()?;
            files.try_into().map_err(|_| Failure::Invalid)?
        };
        self.pair
            .commit(mask, &mut hook, serve, |old, targets, retained| {
                require(
                    targets == selected
                        && first.iter().all(|c| {
                            c.path == old.role(&s.owner.dir.join("slots"), c.volume, c.role)
                        }),
                )?;
                let epoch = s.epoch.read().map_err(|_| Failure::Unavailable)?.clone();
                let mut queue = s.queue()?;
                require(queue.len() < s.admission.claims())?;
                let ticket = Ticket {
                    id: Arc::new(()),
                    epoch,
                    bill: Charge {
                        packs: first.each_ref().map(|c| c.pack),
                        files: first.iter().map(Claim::count).sum(),
                        bytes: first
                            .iter()
                            .try_fold(0u64, |s, c| s.checked_add(c.bytes))
                            .ok_or(Failure::Limit)?,
                        depth: queue.len() + 1,
                    },
                };
                queue.push(Entry {
                    id: ticket.id.clone(),
                    epoch: ticket.epoch.clone(),
                    targets: selected.to_vec(),
                    job: Some(Job {
                        retained,
                        files: Vec::from(first),
                    }),
                    failed: false,
                });
                Ok(ticket)
            })
    }
}

impl Subsets<'_> {
    pub fn prepare(
        &self,
        index: usize,
        policy: pair::ReadLease,
        hook: impl FnMut(Edge) -> bool,
    ) -> Result<Bill> {
        self.0.pair.prepare_with(index, policy, hook)
    }

    pub fn select(
        &self,
        index: usize,
        hook: impl FnMut(Edge) -> bool,
        serve: impl FnOnce(&Grant),
    ) -> Result<(Grant, Ticket<1>)> {
        let target = *self.0.targets.get(index).ok_or(Failure::Invalid)?;
        self.0.commit(1 << index, [target], hook, serve)
    }
}
