//! One-role replacement. Only a continuously guarded binding can retain its indexes.
use super::*;
use alarm::Watch;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Policy {
    Full,
    Live,
}

struct Plan {
    volume: usize,
    role: usize,
    root: Vec<u8>,
    donors: [usize; K],
    mask: u8,
}

pub struct Built {
    generation: Arc<()>,
    plan: Plan,
    bytes: Vec<u8>,
}

impl Built {
    pub(super) fn root(&self) -> &[u8] {
        &self.plan.root
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn donors(&self) -> [usize; K] {
        self.plan.donors
    }
    pub fn root_bytes(&self) -> usize {
        self.plan.root.len()
    }
}

pub struct Isolated {
    generation: Arc<()>,
    plan: Plan,
    retained: Watch,
}

pub struct Verified {
    generation: Arc<()>,
    volume: usize,
    mask: u8,
    replacement: Holder,
    alignment: Option<Alignment>,
    bytes: [usize; K + 3],
}

impl Verified {
    /// Five pack roles, then the key file. Donors and the root were charged at rebuild.
    pub fn read_bytes(&self) -> [usize; K + 3] {
        self.bytes
    }
    pub fn identity(&self) -> Result<[u64; 2]> {
        self.replacement.identity()
    }
}

pub(super) fn authenticate(parts: &[Part<'_>], role: usize, bytes: &[u8]) -> Result<()> {
    for p in parts {
        let (at, n) = if role == K + 2 {
            (p.keys, p.table)
        } else {
            (p.start, p.size)
        };
        require(sum(&bytes[at..at + n]) == p.digest(role))?;
    }
    Ok(())
}

impl Binding {
    pub(super) fn layout<'a>(
        &self,
        i: usize,
        root: &'a [u8],
    ) -> Result<(Vec<Part<'a>>, usize, usize)> {
        let v = &self.chain.volumes[i];
        require(sum(root) == v.root_digest)?;
        PinSet {
            domain: self.domain,
            epoch: self.epoch,
            generations: v.count,
            root_sha256: &hash(root),
        }
        .layout(root)
    }

    fn rebuild(&self, i: usize, role: usize) -> Result<Built> {
        self.reconstruct(
            i,
            role,
            Location::flat(&self.alarm.path.join(i.to_string())),
        )
    }

    pub(super) fn reconstruct(&self, i: usize, role: usize, at: Location<'_>) -> Result<Built> {
        let v = self.chain.volumes.get(i).ok_or(Failure::Invalid)?;
        if role >= K + 2 {
            return Err(Failure::Invalid);
        }
        let mask = self.masks[i] & !(1 << role);
        let copy = self.masks[i].trailing_ones();
        if at.banks.is_none() && mask.trailing_ones() != copy {
            return Err(Failure::Invalid);
        }
        let files = v
            .packs
            .iter()
            .filter(|h| h.role != role)
            .take(K)
            .collect::<Vec<_>>();
        let files: [&Holder; K] = files.try_into().map_err(|_| Failure::Invalid)?;
        let donors = files.map(|h| h.role);
        let dir = at.role(copy as usize);
        let (_, _, root) = checked(&dir.join(format!("{copy}.root")), v.count * ROOT)?;
        let (parts, size, _) = self.layout(i, &root)?;
        let mut basis = Vec::with_capacity(K);
        for h in files {
            let bytes = h.readback(size)?;
            authenticate(&parts, h.role, &bytes)?;
            basis.push((h.role, bytes));
        }
        let mut bytes = Vec::with_capacity(size);
        for start in (0..size).step_by(PAGE) {
            let slices = std::array::from_fn::<_, K, _>(|j| {
                let (r, b) = &basis[j];
                (*r, &b[start..start + PAGE])
            });
            bytes.extend(codec::repair_page(K, role, &slices).ok_or(Failure::Corrupt)?);
        }
        authenticate(&parts, role, &bytes)?;
        Ok(Built {
            generation: self.generation.clone(),
            plan: Plan {
                volume: i,
                role,
                root,
                donors,
                mask,
            },
            bytes,
        })
    }

    fn readback(&mut self, change: Isolated, policy: Policy) -> Result<Verified> {
        let Plan {
            volume: i,
            role,
            root,
            donors,
            mask,
        } = change.plan;
        self.alarm.replace(i, mask)?;
        change.retained.check()?;
        let v = &self.chain.volumes[i];
        let (parts, size, keys) = self.layout(i, &root)?;
        let mut alignment = v.alignment;
        let path = self
            .alarm
            .path
            .join(i.to_string())
            .join(format!("{role}.pack"));
        let replacement = Holder::attach(path, role, size, &mut alignment, self.direct)?;
        let mut bytes = [0; K + 3];
        authenticate(&parts, role, &replacement.readback(size)?)?;
        bytes[role] = size;
        for h in &v.packs {
            if h.role == role {
                require(h.identity()? != replacement.identity()?)?;
                continue;
            }
            h.check()?;
            if policy == Policy::Full && !donors.contains(&h.role) {
                authenticate(&parts, h.role, &h.readback(size)?)?;
                bytes[h.role] = size;
            }
        }
        v.index.check()?;
        if policy == Policy::Full {
            authenticate(&parts, K + 2, &v.index.readback(keys)?)?;
            bytes[K + 2] = keys;
        }
        self.alarm.check()?;
        Ok(Verified {
            generation: change.generation,
            volume: i,
            mask,
            replacement,
            alignment,
            bytes,
        })
    }
}

impl Owner {
    pub fn rebuild(&self, grant: &Grant, volume: usize, role: usize) -> Result<Built> {
        let guard = self.read()?;
        let s = guard.as_ref().ok_or(Failure::Unavailable)?;
        s.check(grant)?;
        let built = s.rebuild(volume, role);
        s.check(grant)?;
        if matches!(built, Err(Failure::Corrupt | Failure::Unavailable)) {
            s.broken.store(true, Ordering::Release);
        }
        built
    }

    /// Stage privately outside the watched tree. Only rename into the target after isolation.
    pub fn isolate(&self, grant: &Grant, built: Built) -> Result<Isolated> {
        let mut guard = self.state.write().map_err(|_| Failure::Unavailable)?;
        let s = guard.as_mut().ok_or(Failure::Unavailable)?;
        s.check(grant)?;
        if !Arc::ptr_eq(&s.generation, &built.generation) {
            return Err(Failure::Stale);
        }
        let plan = built.plan;
        let retained = s
            .alarm
            .retain(plan.volume, s.masks[plan.volume], plan.role)?;
        s.check(grant)?;
        s.paused = true;
        s.generation = Arc::new(());
        Ok(Isolated {
            generation: s.generation.clone(),
            plan,
            retained,
        })
    }

    fn paused<T>(
        &self,
        generation: &Arc<()>,
        f: impl FnOnce(&mut Binding) -> Result<T>,
    ) -> Result<T> {
        let mut guard = self.state.write().map_err(|_| Failure::Unavailable)?;
        let s = guard.as_mut().ok_or(Failure::Unavailable)?;
        if !s.paused || !Arc::ptr_eq(&s.generation, generation) {
            return Err(Failure::Stale);
        }
        let result = f(s);
        if result.is_err() {
            guard.take();
        }
        result
    }

    /// Require a synced, closed, immutable candidate at the selected path.
    pub fn readback(&self, change: Isolated, policy: Policy) -> Result<Verified> {
        let generation = change.generation.clone();
        self.paused(&generation, |s| s.readback(change, policy))
    }

    pub fn install(&self, ready: Verified) -> Result<Grant> {
        self.paused(&ready.generation, |s| {
            s.alarm.check()?;
            let v = &mut s.chain.volumes[ready.volume];
            ready.replacement.check()?;
            let role = ready.replacement.role;
            match v.packs.binary_search_by_key(&role, |p| p.role) {
                Ok(j) => v.packs[j] = ready.replacement,
                Err(j) => v.packs.insert(j, ready.replacement),
            }
            s.masks[ready.volume] = ready.mask;
            v.alignment = ready.alignment;
            v.check()?;
            s.alarm.check()?;
            s.paused = false;
            Ok(Grant(s.generation.clone()))
        })
    }

    pub fn identity(&self, grant: &Grant, i: usize, role: usize) -> Result<[u64; 2]> {
        let guard = self.read()?;
        let s = guard.as_ref().ok_or(Failure::Unavailable)?;
        s.check(grant)?;
        let h = s
            .chain
            .volumes
            .get(i)
            .and_then(|v| v.packs.iter().find(|h| h.role == role))
            .ok_or(Failure::Invalid)?;
        h.check()?;
        h.identity()
    }
}
