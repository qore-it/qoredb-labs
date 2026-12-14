//! Online transfer into an explicitly nonvoting Complete replica.
//! Peer and operator messages use the trusted transport of the quorum experiment.

use super::*;
use branches::Image;

mod budget;
mod switch;
#[cfg(test)]
mod tests;

pub use budget::{Allowance, Reservation};
pub(super) use switch::Enrollment;
pub use switch::promote;

const LEARNER: u8 = 3;
pub const MAX_PIECE: usize = 1024 * 1024;
pub const MAX_RUN: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Inline,
    Striped,
    Protected,
}

/// Include a protected zero-history base, never a fourth vote.
pub fn bootstrap(root: &Path, placement: [u8; 3]) -> Result<Config> {
    bootstrap_with(root, placement, Layout::Inline)
}

pub fn bootstrap_with(root: &Path, placement: [u8; 3], layout: Layout) -> Result<Config> {
    storage::initialize(root, Design::Complete, placement, Some(layout))
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Base {
    config: Config,
    id: StoreId,
    pub head: Head,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Window {
    base: Base,
    through: Head,
    term: u64,
    lost: u8,
}

/// Worst-case work per scheduling interval, after charging foreground work.
#[derive(Debug, Clone, Copy)]
pub struct Capacity {
    pub available_bytes: u64,
    pub incoming_bytes: u64,
    pub installs: u64,
    pub arrivals: u64,
}

impl Window {
    /// A background copy can advance to a common learned prefix even during
    /// a later vote. This never grants the right to serve that prefix.
    pub fn prefix(
        donors: [&Replica; 2],
        base: Base,
        lost: u8,
        capacity: Capacity,
        ceiling: u64,
    ) -> Result<Option<Self>> {
        capacity.check()?;
        let [a, b] = donors;
        if lost >= LEARNER || a.state.member == b.state.member || a.state.term != b.state.term {
            return Err(Failure::NoQuorum);
        }
        for d in donors {
            if d.state.member == lost
                || d.state.member >= LEARNER
                || d.state.config != base.config
                || !d.healthy()
                || d.state.term == 0
                || d.state.head.slot < base.head.slot
                || d.head_at(base.head.slot)? != base.head
            {
                return Err(Failure::Stale);
            }
        }
        let slot = ceiling
            .min(a.state.head.slot)
            .min(b.state.head.slot)
            .min(base.head.slot.saturating_add(MAX_RUN as u64));
        if slot <= base.head.slot {
            return Ok(None);
        }
        let cut = Self {
            through: a.head_at(slot)?,
            term: a.state.term,
            lost,
            base,
        };
        cut.check()?;
        cut.source(b)?;
        Ok(Some(cut))
    }

    pub fn pin(donors: [&Replica; 2], base: Base, lost: u8, capacity: Capacity) -> Result<Self> {
        capacity.check()?;
        let [a, b] = donors;
        if a.state.member == b.state.member || a.state.term != b.state.term {
            return Err(Failure::NoQuorum);
        }
        let cut = Self {
            base,
            through: a.state.head.clone(),
            term: a.state.term,
            lost,
        };
        cut.check()?;
        for r in donors {
            if r.state.head != cut.through || r.state.accepted.is_some() {
                return Err(Failure::Unknown);
            }
            cut.source(r)?;
        }
        Ok(cut)
    }

    fn check(&self) -> Result<()> {
        self.base.config.check()?;
        if self.lost >= LEARNER
            || self.base.config.design != Design::Complete
            || self.base.config.generation != 1
            || self.term == 0
            || self.base.head.slot >= self.through.slot
            || self.base.head.policy > self.through.policy
            || self.through.policy > self.through.slot
        {
            return Err(Failure::Invalid);
        }
        Ok(())
    }

    fn source(&self, r: &Replica) -> Result<()> {
        if !r.healthy()
            || r.state.config != self.base.config
            || r.state.member == self.lost
            || r.state.member >= LEARNER
            || r.state.term < self.term
            || r.state.head.slot < self.through.slot
            || r.head_at(self.base.head.slot)? != self.base.head
            || r.head_at(self.through.slot)? != self.through
        {
            return Err(Failure::Stale);
        }
        Ok(())
    }

    fn id(&self) -> Result<String> {
        Ok(digest(&encode(self)?))
    }

    pub fn through(&self) -> &Head {
        &self.through
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Piece {
    source: u8,
    window: String,
    record: Record,
    image: Option<Image>,
    checksum: String,
}

impl Piece {
    fn digest(&self) -> Result<String> {
        Ok(digest(&encode(&(
            self.source,
            &self.window,
            &self.record,
            &self.image,
        ))?))
    }

    pub fn bytes(&self) -> Result<usize> {
        let n = encode(self)?.len();
        if n > MAX_PIECE {
            return Err(Failure::Limit);
        }
        Ok(n)
    }
}

impl Replica {
    /// Serve one immutable, already learned decision, even as later slots arrive.
    pub fn export(&mut self, cut: &Window, slot: u64, materialize: bool) -> Result<Piece> {
        cut.check()?;
        cut.source(self)?;
        if slot <= cut.base.head.slot || slot > cut.through.slot {
            return Err(Failure::Invalid);
        }
        let (record, image) = self.extract(slot, materialize)?;
        let mut p = Piece {
            source: self.state.member,
            window: cut.id()?,
            record,
            image,
            checksum: String::new(),
        };
        p.checksum = p.digest()?;
        p.bytes()?;
        Ok(p)
    }
}

pub struct Learner {
    node: Replica,
    window: Option<Window>,
}

impl Learner {
    pub fn open(root: &Path, config: Config) -> Result<Self> {
        let node = Replica::recover(root, config, LEARNER)?;
        let window = node.window()?;
        if config.design != Design::Complete
            || config.generation != 1
            || node.state.term != 0
            || node.state.accepted.is_some()
            || node.state.enrollment.is_some()
        {
            return Err(Failure::Corrupt);
        }
        let this = Self { node, window };
        let tip = &this.node.state.head;
        if let Some(w) = &this.window {
            w.check()?;
            if w.base.config != config
                || w.base.id != this.node.identity()?
                || w.base.head.slot > tip.slot
                || this.node.head_at(w.base.head.slot)? != w.base.head
                || tip.slot > w.through.slot
                || (tip.slot == w.through.slot && tip != &w.through)
            {
                return Err(Failure::Corrupt);
            }
        } else if *tip != Head::initial(config.domain) {
            return Err(Failure::Corrupt);
        }
        Ok(this)
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        self.node.snapshot()
    }

    pub fn persistence(&self) -> ClosureWork {
        self.node.persistence()
    }

    pub fn take_index_work(&mut self) -> branches::IndexWork {
        self.node.take_index_work()
    }

    /// A restart can resume the original cut even if the donors have advanced.
    pub fn pending_window(&self) -> Result<Option<&Window>> {
        if !self.node.healthy() {
            return Err(Failure::Unavailable);
        }
        Ok(self
            .window
            .as_ref()
            .filter(|w| w.through != self.node.state.head))
    }

    pub fn base(&self) -> Result<Base> {
        if !self.node.healthy() {
            return Err(Failure::Unavailable);
        }
        Ok(Base {
            config: self.node.state.config,
            id: self.node.identity()?,
            head: self.node.state.head.clone(),
        })
    }

    /// A resumed window must be identical. A new one starts at the closed tip.
    pub fn begin(&mut self, cut: &Window) -> Result<()> {
        cut.check()?;
        if !self.node.healthy() {
            return Err(Failure::Unavailable);
        }
        if let Some(prev) = &self.window {
            if prev == cut {
                return Ok(());
            }
            if self.node.state.head != prev.through || cut.term < prev.term {
                return Err(Failure::Stale);
            }
        }
        if self.base()? != cut.base {
            return Err(Failure::Stale);
        }
        self.node.set_window(cut)?;
        self.window = Some(cut.clone());
        Ok(())
    }

    pub fn install(&mut self, p: &Piece, use_image: bool) -> Result<Head> {
        self.install_pieces(std::slice::from_ref(p), use_image, None)
            .map(|r| r.0)
    }

    /// Validate all pieces before one durable frontier update. As with a
    /// single install, reopen on any uncertain outcome before resuming.
    pub fn install_run(&mut self, pieces: &[Piece]) -> Result<Head> {
        self.install_pieces(pieces, false, None).map(|r| r.0)
    }

    /// Share a serving catalog commit without merging any learned positions.
    pub fn install_grouped(&mut self, pieces: &[Piece]) -> Result<(Head, PublicationWork)> {
        self.install_pieces(pieces, false, Some(&mut |_| Ok(())))
    }

    fn install_pieces(
        &mut self,
        pieces: &[Piece],
        use_image: bool,
        grouped: Option<&mut dyn FnMut(usize) -> crate::Result<()>>,
    ) -> Result<(Head, PublicationWork)> {
        if pieces.is_empty() || pieces.len() > MAX_RUN {
            return Err(Failure::Limit);
        }
        let cut = self.window.as_ref().ok_or(Failure::Invalid)?;
        if !self.node.healthy() {
            return Err(Failure::Unavailable);
        }
        let mut cursor = self.node.state.head.clone();
        let mut run = Vec::with_capacity(pieces.len());
        for p in pieces {
            cursor = cut.verify(p, &cursor)?;
            let image = if use_image {
                Some(p.image.as_ref().ok_or(Failure::Invalid)?)
            } else {
                None
            };
            run.push((&p.record, cursor.clone(), image));
        }
        let cost = self.node.install_records(&run, |_| Ok(()), grouped)?;
        Ok((cursor, cost))
    }
}

impl Window {
    fn verify(&self, p: &Piece, prior: &Head) -> Result<Head> {
        p.bytes()?;
        if p.source >= LEARNER
            || p.source == self.lost
            || p.window != self.id()?
            || p.record.prior != *prior
        {
            return Err(Failure::Stale);
        }
        if p.digest()? != p.checksum {
            return Err(Failure::Corrupt);
        }
        let next = p.record.prior.advance(&p.record.command)?;
        if next.slot > self.through.slot || (next.slot == self.through.slot && next != self.through)
        {
            return Err(Failure::Corrupt);
        }
        Ok(next)
    }
}
