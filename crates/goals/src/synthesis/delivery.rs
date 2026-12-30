//! Bounded, crash-only model of selective delivery *after* selection.
//! Private constructors stand for authenticated messages. Shared cells model
//! a trusted current fence; they are not a network or durability mechanism.
use std::{cell::Cell, collections::BTreeMap, rc::Rc};

mod remount;
mod takeover;
pub use remount::{Installed, Tails};
pub use takeover::{Boundary, Checkpoint, Recovered};

type Result<T> = std::result::Result<T, String>;
type Domain = Rc<()>;
type Epoch = Rc<Lease>;

struct Lease {
    live: Cell<bool>,
    through: Cell<u64>,
    permission: Cell<(u64, bool)>,
}

#[derive(Clone)]
pub struct Fence {
    epoch: Epoch,
    through: u64,
    policy: u64,
}

impl Fence {
    fn check(&self, live: &Self, holder: &Epoch) -> Result<()> {
        if self.through != live.through {
            return Err("stale decision cut".into());
        }
        self.check_pin(live, holder)
    }

    fn check_pin(&self, live: &Self, holder: &Epoch) -> Result<()> {
        let epoch = &self.epoch;
        if !epoch.live.get()
            || !Rc::ptr_eq(epoch, holder)
            || !Rc::ptr_eq(epoch, &live.epoch)
            || self.through > live.through
            || live.through != epoch.through.get()
            || self.policy != live.policy
            || epoch.permission.get() != (self.policy, true)
        {
            return Err("not current or permitted".into());
        }
        Ok(())
    }
}

/// The reader may pick an owner after receiving this common grant.
#[derive(Clone)]
pub struct Grant {
    fence: Fence,
    outstanding: BTreeMap<u16, u64>,
}

impl Grant {
    pub fn exceptions(&self) -> usize {
        self.outstanding.len()
    }
}

/// Strong control: an in-path sequencer knows the target at forwarding.
pub struct Marker {
    fence: Fence,
    owner: u16,
    required: u64,
}

#[derive(Clone)]
pub struct Post<T> {
    domain: Domain,
    epoch: Epoch,
    owner: u16,
    position: u64,
    previous: u64,
    width: usize,
    effect: T,
}

impl<T> Post<T> {
    pub fn owner(&self) -> u16 {
        self.owner
    }
    pub fn position(&self) -> u64 {
        self.position
    }
}

#[derive(Clone)]
pub struct Receipt {
    epoch: Epoch,
    owner: u16,
    through: u64,
}

/// One non-rollback installation. A checkpoint is not a live owner.
pub struct Owner<T> {
    epoch: Epoch,
    id: u16,
    prefix: Vec<(u64, T)>,
}

impl<T> Owner<T> {
    fn last(&self) -> u64 {
        self.prefix.last().map_or(0, |p| p.0)
    }

    pub fn apply(&mut self, post: &Post<T>) -> Result<Receipt>
    where
        T: Clone,
    {
        if !Rc::ptr_eq(&self.epoch, &post.epoch) || !self.epoch.live.get() || self.id != post.owner
        {
            return Err("wrong installation".into());
        }
        if post.position > self.last() {
            if post.previous != self.last() {
                return Err("missing earlier effect".into());
            }
            self.prefix.push((post.position, post.effect.clone()));
        }
        // An authentic replay on the same selected stream is idempotent.
        Ok(Receipt {
            epoch: self.epoch.clone(),
            owner: self.id,
            through: self.last(),
        })
    }

    fn covered(&self, required: u64) -> Result<&[(u64, T)]> {
        if self.last() < required {
            return Err("uninstalled obligation".into());
        }
        Ok(&self.prefix)
    }

    pub fn view(&self, grant: &Grant, live: &Fence) -> Result<&[(u64, T)]> {
        grant.fence.check(live, &self.epoch)?;
        self.covered(grant.outstanding.get(&self.id).copied().unwrap_or(0))
    }

    /// A historical decision cut survives unrelated publications, not
    /// a revoked installation or a change in permission.
    pub fn pinned(&self, grant: &Grant, live: &Fence) -> Result<&[(u64, T)]> {
        grant.fence.check_pin(live, &self.epoch)?;
        let data = self.covered(grant.outstanding.get(&self.id).copied().unwrap_or(0))?;
        Ok(&data[..data.partition_point(|(pos, _)| *pos <= grant.fence.through)])
    }

    pub fn marked(&self, marker: &Marker, live: &Fence) -> Result<&[(u64, T)]> {
        marker.fence.check(live, &self.epoch)?;
        if marker.owner != self.id {
            return Err("foreign marker".into());
        }
        self.covered(marker.required)
    }
}

pub struct Router {
    domain: Domain,
    epoch: Epoch,
    tails: Vec<u64>,
    outstanding: BTreeMap<u16, u64>,
}

impl Drop for Router {
    fn drop(&mut self) {
        self.epoch.live.set(false);
    }
}

impl Router {
    pub fn start<T>(count: usize) -> Result<(Self, Vec<Owner<T>>)> {
        if !(1..=65536).contains(&count) {
            return Err("invalid owner count".into());
        }
        Ok(Self::mount(
            Rc::new(()),
            0,
            (0..count).map(|_| Vec::new()).collect(),
            true,
        ))
    }

    fn mount<T>(
        domain: Domain,
        through: u64,
        data: Vec<Vec<(u64, T)>>,
        allowed: bool,
    ) -> (Self, Vec<Owner<T>>) {
        let epoch = Rc::new(Lease {
            live: Cell::new(true),
            through: Cell::new(through),
            permission: Cell::new((0, allowed)),
        });
        let owners: Vec<_> = data
            .into_iter()
            .enumerate()
            .map(|(i, prefix)| Owner {
                epoch: epoch.clone(),
                id: i as u16,
                prefix,
            })
            .collect();
        let tails = owners.iter().map(Owner::last).collect();
        (
            Self {
                domain,
                epoch,
                tails,
                outstanding: BTreeMap::new(),
            },
            owners,
        )
    }

    pub fn fence(&self) -> Fence {
        Fence {
            epoch: self.epoch.clone(),
            through: self.epoch.through.get(),
            policy: self.epoch.permission.get().0,
        }
    }

    /// Permission renewal is independent of whether a business event was written.
    pub fn permission(&mut self, allowed: bool) -> Result<()> {
        let next = self
            .epoch
            .permission
            .get()
            .0
            .checked_add(1)
            .ok_or("policy exhausted")?;
        self.epoch.permission.set((next, allowed));
        Ok(())
    }

    pub fn grant(&self) -> Grant {
        Grant {
            fence: self.fence(),
            outstanding: self.outstanding.clone(),
        }
    }

    pub fn marker(&self, owner: u16) -> Result<Marker> {
        let required = *self.tails.get(usize::from(owner)).ok_or("unknown owner")?;
        Ok(Marker {
            fence: self.fence(),
            owner,
            required,
        })
    }

    /// One selected decision, including the retry owner on a non-write.
    /// The caller must supply the complete relevance set, not predictions.
    pub fn publish<T>(&mut self, mut effects: Vec<(u16, T)>) -> Result<Vec<Post<T>>> {
        let width = effects.len();
        effects.sort_unstable_by_key(|e| e.0);
        if width == 0
            || effects.windows(2).any(|pair| pair[0].0 == pair[1].0)
            || effects.iter().any(|e| usize::from(e.0) >= self.tails.len())
        {
            return Err("invalid or duplicate destination".into());
        }
        let position = self
            .epoch
            .through
            .get()
            .checked_add(1)
            .ok_or("position exhausted")?;
        let mut posts = Vec::with_capacity(width);
        for (owner, effect) in effects {
            let previous = std::mem::replace(&mut self.tails[usize::from(owner)], position);
            self.outstanding.insert(owner, position);
            posts.push(Post {
                domain: self.domain.clone(),
                epoch: self.epoch.clone(),
                owner,
                position,
                previous,
                width,
                effect,
            });
        }
        self.epoch.through.set(position);
        Ok(posts)
    }

    pub fn confirm(&mut self, receipt: &Receipt) -> Result<bool> {
        if !Rc::ptr_eq(&self.epoch, &receipt.epoch) {
            return Err("stale or foreign receipt".into());
        }
        if self.outstanding.get(&receipt.owner) != Some(&receipt.through) {
            return Ok(false);
        }
        self.outstanding.remove(&receipt.owner);
        Ok(true)
    }
}
