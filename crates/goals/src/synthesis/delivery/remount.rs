//! Separate, conditional recovery control. Only an independently selected
//! directory can tell a successor which chains to follow after losing ACKs.
use super::*;

#[derive(Clone)]
pub struct Tails {
    domain: Domain,
    through: u64,
    last: Vec<u64>,
}

#[derive(Clone)]
pub struct Installed<T> {
    domain: Domain,
    id: u16,
    prefix: Vec<(u64, T)>,
}

impl Router {
    /// Copying the entire vector is charged separately from a read grant.
    pub fn directory(&self) -> Tails {
        Tails {
            domain: self.domain.clone(),
            through: self.epoch.through.get(),
            last: self.tails.clone(),
        }
    }

    /// Models obtaining a checked, durable installation, not a live read.
    pub fn retain<T: Clone>(&self, owner: &Owner<T>) -> Result<Installed<T>> {
        if !Rc::ptr_eq(&owner.epoch, &self.epoch) {
            return Err("foreign owner".into());
        }
        Ok(Installed {
            domain: self.domain.clone(),
            id: owner.id,
            prefix: owner.prefix.clone(),
        })
    }
}

impl Boundary {
    /// Each lookup provides the entire selected position. Hold its location
    /// only once even if several owners need different parts of that record.
    /// `reserved` counts other disjoint positions outside the selected cut.
    pub fn remount<T: Clone>(
        self,
        directory: Tails,
        parts: Vec<Installed<T>>,
        reserved: usize,
        mut lookup: impl FnMut(u64) -> Option<Vec<Post<T>>>,
    ) -> Result<Recovered<T>> {
        let limit = super::super::resident::WIDTH
            .checked_sub(reserved)
            .ok_or("unavailable budget")?;
        if !Rc::ptr_eq(&self.domain, &directory.domain)
            || self.through != directory.through
            || directory.last.len() != self.count
            || parts.len() != self.count
        {
            return Err("wrong selection or inventory".into());
        }
        let mut data = Vec::with_capacity(parts.len());
        for (i, part) in parts.into_iter().enumerate() {
            if !Rc::ptr_eq(&self.domain, &part.domain) || usize::from(part.id) != i {
                return Err("wrong installation".into());
            }
            data.push(part.prefix);
        }
        let mounted_effects = data.iter().map(Vec::len).sum();
        let (mut router, owners) = Router::mount(self.domain, self.through, data, false);
        let mut fetched = BTreeMap::new();
        let mut replay: BTreeMap<u64, Vec<Post<T>>> = BTreeMap::new();
        for (i, &want) in directory.last.iter().enumerate() {
            let have = router.tails[i];
            if want == have {
                continue;
            }
            let mut pos = want;
            while pos != have {
                if pos < have {
                    return Err("inconsistent prefix".into());
                }
                let spent = fetched.len();
                let batch = match fetched.entry(pos) {
                    std::collections::btree_map::Entry::Occupied(row) => row.into_mut(),
                    std::collections::btree_map::Entry::Vacant(slot) => {
                        if spent == limit {
                            return Err("recovery union exceeded".into());
                        }
                        let record = lookup(pos).ok_or("missing selected position")?;
                        if record.is_empty()
                            || record.iter().any(|p| {
                                !Rc::ptr_eq(&p.domain, &router.domain)
                                    || p.position != pos
                                    || p.width != record.len()
                                    || p.previous >= pos
                            })
                            || record.windows(2).any(|w| w[0].owner >= w[1].owner)
                        {
                            return Err("wrong selected record".into());
                        }
                        slot.insert(record)
                    }
                };
                let mut effect = batch
                    .iter()
                    .find(|p| usize::from(p.owner) == i)
                    .ok_or("missing owner effect")?
                    .clone();
                effect.epoch = router.epoch.clone();
                let previous = effect.previous;
                replay.entry(pos).or_default().push(effect);
                pos = previous;
            }
            router.outstanding.insert(i as u16, want);
        }
        router.tails = directory.last;
        Ok(Recovered {
            router,
            owners,
            replay: replay.into_values().collect(),
            mounted_effects,
        })
    }
}
