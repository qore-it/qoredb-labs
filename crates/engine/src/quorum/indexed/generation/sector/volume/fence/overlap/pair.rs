//! Two independently staged roles, with one serialized selector writer.
use super::*;
use std::sync::MutexGuard;

type Target = (usize, usize);

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ReadLease {
    Held,
    Pinned,
}

enum Slot {
    Empty,
    Dirty,
    Prepared(Box<Ready>),
    Done,
}

struct Lane {
    target: Target,
    observer: Arc<()>,
    slot: Mutex<Slot>,
}

pub struct Pair<'a> {
    exchange: &'a Exchange,
    debt: MutexGuard<'a, Vec<Target>>,
    grant: RwLock<Grant>,
    lanes: [Lane; 2],
}

impl PinSet<'_> {
    pub fn paired(
        &self,
        dir: &Path,
        expected: &Selection,
        adaptive: bool,
    ) -> Result<(Exchange, Grant)> {
        self.open_bounded(dir, expected, adaptive, true, 2)
    }
}

impl Exchange {
    pub fn reserve<'a>(&'a self, g: &Grant, targets: [Target; 2]) -> Result<Pair<'a>> {
        if self.limit < 2 || targets[0] == targets[1] {
            return Err(Failure::Invalid);
        }
        let mut debt = self.debt.try_lock().map_err(|_| Failure::Unavailable)?;
        if !debt.is_empty() {
            return Err(Failure::Unavailable);
        }
        let lease = self.lease(g)?;
        let s = lease.state()?;
        let lane = |(i, r)| -> Result<Lane> {
            s.selected.next(i, r)?;
            Ok(Lane {
                target: (i, r),
                observer: s.binding.alarm.identity(i)?,
                slot: Mutex::new(Slot::Empty),
            })
        };
        let lanes = [lane(targets[0])?, lane(targets[1])?];
        debt.extend(targets);
        Ok(Pair {
            exchange: self,
            debt,
            grant: RwLock::new(g.clone()),
            lanes,
        })
    }
}

impl Lane {
    fn check(&self, s: &Live) -> Result<()> {
        let id = s.binding.alarm.identity(self.target.0)?;
        if !Arc::ptr_eq(&id, &self.observer) {
            return Err(Failure::Stale);
        }
        Ok(())
    }
}

impl Drop for Pair<'_> {
    fn drop(&mut self) {
        for lane in &mut self.lanes {
            if matches!(lane.slot.get_mut(), Ok(Slot::Empty | Slot::Done)) {
                self.debt.retain(|&t| t != lane.target);
            }
        }
    }
}

impl Pair<'_> {
    pub(super) fn current(&self) -> Result<Lease<'_>> {
        let grant = self
            .grant
            .try_read()
            .map_err(|_| Failure::Unavailable)?
            .clone();
        self.exchange.lease(&grant)
    }

    pub fn prepare(&self, index: usize, hook: impl FnMut(Edge) -> bool) -> Result<Bill> {
        self.prepare_with(index, ReadLease::Held, hook)
    }

    pub fn prepare_with(
        &self,
        index: usize,
        policy: ReadLease,
        mut hook: impl FnMut(Edge) -> bool,
    ) -> Result<Bill> {
        let lane = self.lanes.get(index).ok_or(Failure::Invalid)?;
        let (i, r) = lane.target;
        let mut slot = lane.slot.try_lock().map_err(|_| Failure::Unavailable)?;
        if !matches!(*slot, Slot::Empty) {
            return Err(Failure::Invalid);
        }
        let plan = {
            let lease = self.current()?;
            let s = lease.state()?;
            lane.check(s)?;
            let plan = Candidate::rebuild(s, i, r);
            lease.state()?;
            if matches!(plan, Err(Failure::Corrupt | Failure::Unavailable)) {
                s.binding.broken.store(true, Ordering::Release);
            }
            plan?
        };
        signal(&mut hook, Edge::Built)?;
        *slot = Slot::Dirty;
        let mut staged = plan.place(&self.exchange.dir)?;
        signal(&mut hook, Edge::Staged)?;
        let lease = self.current()?;
        let s = lease.state()?;
        lane.check(s)?;
        // Only the untouched volume can still use this observer after another cut.
        staged.next = s.selected.next(i, r)?;
        let readback = staged.pin(s)?;
        let ready = match policy {
            ReadLease::Held => {
                let ready = readback.read(&mut hook)?;
                lease.state()?;
                ready
            }
            ReadLease::Pinned => {
                lease.state()?;
                drop(lease);
                // Provisional only: commit must validate the grant and this volume again.
                readback.read(&mut hook)?
            }
        };
        *slot = Slot::Prepared(Box::new(ready));
        Ok(staged.bill)
    }

    /// Select exactly the requested ready subset. Never wait for a missing lane.
    pub fn select(
        &self,
        mask: u8,
        mut hook: impl FnMut(Edge) -> bool,
        serve: impl FnOnce(&Grant),
    ) -> Result<(Grant, usize)> {
        let result = self.commit(mask, &mut hook, serve, |old, targets, retired| {
            drop(retired);
            let mut removed = 0;
            for &(i, r) in targets {
                removed += selection::remove(&old.role(&self.exchange.dir.join("slots"), i, r), r)?;
            }
            Ok(removed)
        })?;
        signal(&mut hook, Edge::Collected)?;
        Ok(result)
    }

    pub(super) fn commit<T>(
        &self,
        mask: u8,
        hook: &mut impl FnMut(Edge) -> bool,
        serve: impl FnOnce(&Grant),
        settle: impl FnOnce(&Selection, &[Target], Vec<Retired>) -> Result<T>,
    ) -> Result<(Grant, T)> {
        if !(1..=3).contains(&mask) {
            return Err(Failure::Invalid);
        }
        let mut grant = self.grant.try_write().map_err(|_| Failure::Unavailable)?;
        let s = self.exchange;
        let mut selected = vec![];
        let mut targets = vec![];
        for (i, lane) in self.lanes.iter().enumerate() {
            if mask & (1 << i) == 0 {
                continue;
            }
            let slot = lane.slot.try_lock().map_err(|_| Failure::Unavailable)?;
            targets.push(lane.target);
            selected.push((lane, slot));
        }
        let validate = |live: &Live| -> Result<()> {
            live.check(&grant)?;
            for (lane, slot) in &selected {
                lane.check(live)?;
                match &**slot {
                    Slot::Prepared(ready) => ready.check()?,
                    Slot::Done => return Err(Failure::Stale),
                    _ => return Err(Failure::Unavailable),
                }
            }
            Ok(())
        };
        let next = {
            let lease = s.lease(&grant)?;
            let live = lease.state()?;
            validate(live)?;
            live.selected.advance(&targets)?
        };
        next.stage(&s.dir)?;
        signal(hook, Edge::Staged)?;
        s.draining.store(true, Ordering::Release);
        let drain = Drain(&s.draining);
        signal(hook, Edge::Draining)?;
        let mut guard = s.live.write().map_err(|_| Failure::Unavailable)?;
        signal(hook, Edge::Locked)?;
        validate(guard.as_ref().ok_or(Failure::Unavailable)?)?;
        next.check_pending(&s.dir)?;
        let mut live = guard.take().ok_or(Failure::Unavailable)?;
        live.marker = Marker::publish(&s.dir, &next)?;
        signal(hook, Edge::Published)?;
        let mut retired = vec![];
        for (lane, slot) in &mut selected {
            let Slot::Prepared(ready) = std::mem::replace(&mut **slot, Slot::Dirty) else {
                return Err(Failure::Unavailable);
            };
            let (i, r) = lane.target;
            retired.push(live.install(i, r, *ready, &next)?);
        }
        let old = std::mem::replace(&mut live.selected, next);
        let fresh = live.issue()?;
        *grant = fresh.clone();
        *guard = Some(live);
        drop(guard);
        drop(drain);
        signal(hook, Edge::Serving)?;
        serve(&fresh);
        let result = settle(&old, &targets, retired)?;
        for (_, slot) in &mut selected {
            **slot = Slot::Done;
        }
        Ok((fresh, result))
    }
}
