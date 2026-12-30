//! Remount a trusted complete base and reissue selected obligations.
//! No old installation or receipt survives the change of generation.
use super::*;

#[derive(Clone)]
pub struct Checkpoint<T> {
    domain: Domain,
    through: u64,
    data: Vec<Vec<(u64, T)>>,
}

/// Linear stand-in for the externally established, fenced selected head.
pub struct Boundary {
    pub(super) domain: Domain,
    pub(super) through: u64,
    pub(super) count: usize,
}

pub struct Recovered<T> {
    pub router: Router,
    pub owners: Vec<Owner<T>>,
    pub replay: Vec<Vec<Post<T>>>,
    pub mounted_effects: usize,
}

impl Router {
    pub fn checkpoint<T: Clone>(&self, owners: &[Owner<T>]) -> Result<Checkpoint<T>> {
        if owners.len() != self.tails.len()
            || owners.iter().enumerate().any(|(i, owner)| {
                usize::from(owner.id) != i
                    || !Rc::ptr_eq(&self.epoch, &owner.epoch)
                    || owner.last() != self.tails[i]
            })
        {
            return Err("checkpoint lacks complete installed prefixes".into());
        }
        Ok(Checkpoint {
            domain: self.domain.clone(),
            through: self.epoch.through.get(),
            data: owners.iter().map(|o| o.prefix.clone()).collect(),
        })
    }

    pub fn fence_off(self) -> Boundary {
        // Drop revokes the live lease. No exception map or tail table
        // passes to the new publisher.
        Boundary {
            domain: self.domain.clone(),
            through: self.epoch.through.get(),
            count: self.tails.len(),
        }
    }
}

impl Boundary {
    /// Batches are surviving authentic records of *selected* decisions,
    /// not arbitrary acceptances. Permission starts closed.
    pub fn recover<T: Clone>(
        self,
        base: Checkpoint<T>,
        batches: &[Vec<Post<T>>],
    ) -> Result<Recovered<T>> {
        if !Rc::ptr_eq(&self.domain, &base.domain)
            || base.data.len() != self.count
            || batches.len() > super::super::resident::WIDTH
            || self.through.checked_sub(base.through) != Some(batches.len() as u64)
        {
            return Err("wrong base or missing or excessive replay".into());
        }
        let mounted_effects = base.data.iter().map(Vec::len).sum();
        let (mut router, owners) = Router::mount(self.domain, base.through, base.data, false);
        let mut replay = Vec::with_capacity(batches.len());
        for batch in batches {
            if batch.is_empty()
                || batch.iter().any(|p| {
                    !Rc::ptr_eq(&p.domain, &router.domain)
                        || p.width != batch.len()
                        || p.position != router.epoch.through.get() + 1
                        || router.tails.get(usize::from(p.owner)) != Some(&p.previous)
                })
            {
                return Err("unavailable or misdirected decision".into());
            }
            let effects = batch.iter().map(|p| (p.owner, p.effect.clone())).collect();
            replay.push(router.publish(effects)?);
        }
        Ok(Recovered {
            router,
            owners,
            replay,
            mounted_effects,
        })
    }
}
