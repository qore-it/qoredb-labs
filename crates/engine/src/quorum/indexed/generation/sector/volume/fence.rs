//! Trial only: an exclusive custodian of private read-only local files.
use super::*;
use alarm::Alarm;
use std::sync::{
    Arc, RwLock,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

mod alarm;
pub mod custody;
pub mod overlap;
#[cfg(test)]
mod tests;

/// A process-local capability; never reload it from a receipt.
#[derive(Clone)]
pub struct Grant(Arc<()>);

pub struct Switch {
    generation: Arc<()>,
    volume: usize,
}

pub struct Owner {
    state: RwLock<Option<Binding>>,
}

struct Binding {
    chain: Chain,
    alarm: Alarm,
    domain: StoreId,
    epoch: u64,
    masks: Vec<u8>,
    direct: bool,
    generation: Arc<()>,
    paused: bool,
    broken: AtomicBool,
    observations: AtomicU64,
}

pub struct Renewal {
    pub grant: Grant,
    pub checked_bytes: u64,
}

impl Binding {
    fn check(&self, grant: &Grant) -> Result<()> {
        if self.paused
            || self.broken.load(Ordering::Acquire)
            || !Arc::ptr_eq(&grant.0, &self.generation)
        {
            return Err(Failure::Stale);
        }
        self.alarm
            .check()
            .inspect_err(|_| self.broken.store(true, Ordering::Release))
    }

    fn restore(&mut self, i: usize) -> Result<u64> {
        let mask = self.masks[i];
        self.alarm.replace(i, mask)?;
        let dir = self.alarm.path.join(i.to_string());
        let v = &mut self.chain.volumes[i];
        let copy = mask.trailing_ones();
        let (_, _, root) = checked(&dir.join(format!("{copy}.root")), v.count * ROOT)?;
        require(sum(&root) == v.root_digest)?;
        let selected = PinSet {
            domain: self.domain,
            epoch: self.epoch,
            generations: v.count,
            root_sha256: &hash(&root),
        };
        let Physical {
            parts,
            index,
            table,
            packs,
            contents,
            alignment,
        } = selected.physical(Location::flat(&dir), &root, mask, self.direct)?;
        match (v.alignment, alignment) {
            (Some(a), Some(b)) => require(a.common_read(b).is_some())?,
            (None, None) => {}
            _ => return Err(Failure::Unavailable),
        }
        for part in parts {
            part.validate(&contents, &table)?;
        }
        let bytes =
            root.len() + table.len() + contents.iter().map(|(_, raw)| raw.len()).sum::<usize>();
        // The authenticated bytes and slot addresses are identical; retain the old maps.
        v.index = index;
        v.packs = packs;
        v.alignment = alignment;
        v.check()?;
        self.alarm.check()?;
        Ok(bytes as u64)
    }
}

impl PinSet<'_> {
    /// All writers, including permission changes, must first withdraw the grant.
    /// Requires a private local XFS tree with no writable handles or mappings.
    pub fn managed(&self, dir: &Path, missing: &[u8], adaptive: bool) -> Result<(Owner, Grant)> {
        self.bind(dir, missing, adaptive, true)
    }

    fn bind(
        &self,
        dir: &Path,
        missing: &[u8],
        adaptive: bool,
        direct: bool,
    ) -> Result<(Owner, Grant)> {
        require(!missing.is_empty() && missing.len() <= LIMIT)?;
        let alarm = Alarm::arm(dir, missing, direct)?;
        let chain = self.open_chain(&alarm.path, missing, adaptive, direct)?;
        alarm.check()?;
        let generation = Arc::new(());
        let grant = Grant(generation.clone());
        let state = Binding {
            chain,
            alarm,
            domain: self.domain,
            epoch: self.epoch,
            masks: missing.to_vec(),
            direct,
            generation,
            paused: false,
            broken: AtomicBool::new(false),
            observations: AtomicU64::new(0),
        };
        Ok((
            Owner {
                state: RwLock::new(Some(state)),
            },
            grant,
        ))
    }
}

impl Owner {
    fn read(&self) -> Result<std::sync::RwLockReadGuard<'_, Option<Binding>>> {
        self.state.read().map_err(|_| Failure::Unavailable)
    }

    pub fn watches(&self) -> Result<usize> {
        let guard = self.read()?;
        Ok(guard.as_ref().ok_or(Failure::Unavailable)?.alarm.count())
    }

    pub fn observations(&self) -> Result<u64> {
        Ok(self
            .read()?
            .as_ref()
            .ok_or(Failure::Unavailable)?
            .observations
            .load(Ordering::Relaxed))
    }

    pub fn point(
        &self,
        grant: &Grant,
        key: u8,
        through: u64,
        sel: Select,
        access: Access,
    ) -> Result<Routed> {
        self.bracket(grant, |chain| chain.resolve(key, through, sel, access))
    }

    fn bracket<T>(&self, grant: &Grant, f: impl FnOnce(&Chain) -> Result<T>) -> Result<T> {
        let guard = self.read()?;
        let state = guard.as_ref().ok_or(Failure::Unavailable)?;
        state.check(grant)?;
        let answer = f(&state.chain);
        state.check(grant)?;
        state.observations.fetch_add(2, Ordering::Relaxed);
        if matches!(answer, Err(Failure::Corrupt | Failure::Unavailable)) {
            state.broken.store(true, Ordering::Release);
        }
        answer
    }

    /// Revoke the current generation without changing the pinned files.
    pub fn rotate(&self, grant: &Grant) -> Result<Grant> {
        let mut guard = self.state.write().map_err(|_| Failure::Unavailable)?;
        let state = guard.as_mut().ok_or(Failure::Unavailable)?;
        state.check(grant)?;
        state.generation = Arc::new(());
        Ok(Grant(state.generation.clone()))
    }

    /// Drain old readers and stop service before touching the selected volume.
    pub fn withdraw(&self, grant: &Grant, volume: usize) -> Result<Switch> {
        let mut guard = self.state.write().map_err(|_| Failure::Unavailable)?;
        let state = guard.as_mut().ok_or(Failure::Unavailable)?;
        state.check(grant)?;
        if volume >= state.masks.len() {
            return Err(Failure::Invalid);
        }
        state.paused = true;
        state.generation = Arc::new(());
        Ok(Switch {
            generation: state.generation.clone(),
            volume,
        })
    }

    /// Reissue only after checking the entire selected volume. Failure retires the owner.
    pub fn renew(&self, switch: Switch) -> Result<Renewal> {
        let mut guard = self.state.write().map_err(|_| Failure::Unavailable)?;
        let prior = guard.as_ref().ok_or(Failure::Unavailable)?;
        if !prior.paused || !Arc::ptr_eq(&switch.generation, &prior.generation) {
            return Err(Failure::Stale);
        }
        let mut state = guard.take().ok_or(Failure::Unavailable)?;
        let checked_bytes = state.restore(switch.volume)?;
        state.paused = false;
        let grant = Grant(state.generation.clone());
        *guard = Some(state);
        Ok(Renewal {
            grant,
            checked_bytes,
        })
    }

    /// Loss of the owner, its observation channel or permission ends every grant.
    pub fn retire(&self) -> Result<()> {
        self.state.write().map_err(|_| Failure::Unavailable)?.take();
        Ok(())
    }
}
