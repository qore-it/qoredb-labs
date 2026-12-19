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
pub struct Ticket {
    id: Arc<()>,
    epoch: Arc<()>,
    bill: Charge,
}

#[derive(Copy, Clone)]
pub struct Charge {
    pub packs: [[u64; 2]; 2],
    pub files: usize,
    pub bytes: u64,
    pub depth: usize,
}

impl Ticket {
    pub fn charge(&self) -> Charge {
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
    files: [Claim; 2],
}

struct Entry {
    ticket: Ticket,
    targets: [Target; 2],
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
    grant: Grant,
    targets: [Target; 2],
}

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

    fn room(&self, targets: [Target; 2], limit: usize) -> Result<()> {
        let epoch = self.epoch.read().map_err(|_| Failure::Unavailable)?;
        let entries = self.queue()?;
        if entries.len() >= limit
            || entries.iter().any(|e| {
                e.failed
                    || !Arc::ptr_eq(&epoch, &e.ticket.epoch)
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
        self.room(targets, self.admission.slots())?;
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
            grant: g.clone(),
            targets,
        })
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

    fn authorized(&self, t: &Ticket) -> Result<RwLockReadGuard<'_, Arc<()>>> {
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
    pub fn reap(&self, ticket: &Ticket, mut observe: impl FnMut(Phase) -> bool) -> Result<usize> {
        let job = {
            let _epoch = self.authorized(ticket)?;
            let mut queue = self.queue()?;
            let entry = queue
                .iter_mut()
                .find(|x| Arc::ptr_eq(&x.ticket.id, &ticket.id))
                .ok_or(Failure::Stale)?;
            entry.job.take().ok_or(Failure::Unavailable)?
        };
        let result = self.settle(ticket, job, &mut observe);
        let _epoch = self.authorized(ticket)?;
        let mut queue = self.queue()?;
        let index = queue
            .iter()
            .position(|x| Arc::ptr_eq(&x.ticket.id, &ticket.id))
            .ok_or(Failure::Stale)?;
        if result.is_ok() {
            queue.swap_remove(index);
        } else {
            queue[index].failed = true;
        }
        result
    }

    fn settle(
        &self,
        t: &Ticket,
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
        mut hook: impl FnMut(Edge) -> bool,
        serve: impl FnOnce(&Grant),
    ) -> Result<(Grant, Ticket)> {
        let s = self.station;
        // Pair holds the sole writer reservation. No other job can consume this space.
        s.room(self.targets, s.admission.claims())?;
        let first = {
            let lease = s.lease(&self.grant)?;
            let live = lease.state()?;
            let files = [
                Claim::capture(live, self.targets[0])?,
                Claim::capture(live, self.targets[1])?,
            ];
            lease.state()?;
            files
        };
        self.pair
            .commit(3, &mut hook, serve, |old, targets, retained| {
                require(
                    targets == self.targets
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
                        bytes: first[0]
                            .bytes
                            .checked_add(first[1].bytes)
                            .ok_or(Failure::Limit)?,
                        depth: queue.len() + 1,
                    },
                };
                queue.push(Entry {
                    ticket: ticket.clone(),
                    targets: self.targets,
                    job: Some(Job {
                        retained,
                        files: first,
                    }),
                    failed: false,
                });
                Ok(ticket)
            })
    }
}
