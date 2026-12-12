use serde::Serialize;

use super::journal::{Error, Journal, Receipt, Request, Result, View};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Design {
    Each,
    Batch,
    Mirror,
    Private,
}

pub const DESIGNS: [Design; 4] = [Design::Each, Design::Batch, Design::Mirror, Design::Private];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Site {
    A,
    B,
    W,
}

impl Design {
    pub fn old_site(self) -> Site {
        match self {
            Self::Each | Self::Batch => Site::W,
            Self::Mirror => Site::B,
            Self::Private => Site::A,
        }
    }

    pub fn width(self) -> usize {
        if self == Self::Each { 1 } else { 2 }
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Work {
    pub appends: Vec<(Site, usize)>,
    pub reads: Vec<(Site, usize, usize)>,
    pub imported_bytes: usize,
    pub wait_for_expiry: bool,
}

impl Work {
    fn read(&mut self, site: Site, journal: &Journal) -> Result<View> {
        let view = journal.reopen()?;
        self.reads.push((site, view.frames, view.feed.len()));
        Ok(view)
    }

    fn append(&mut self, site: Site, bytes: usize) {
        if bytes != 0 {
            self.appends.push((site, bytes));
        }
    }
}

// Persistence and the clock survive a process restart. A's bytes are not here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Reachable {
    pub b: Option<Journal>,
    pub w: Option<Journal>,
    pub expired: bool,
}

impl Reachable {
    pub fn initial() -> Self {
        Self {
            b: Some(Journal::default()),
            w: Some(Journal::default()),
            expired: false,
        }
    }

    pub fn expire(&mut self, design: Design, work: &mut Work) {
        if design.old_site() != Site::W && !self.expired {
            self.expired = true;
            work.wait_for_expiry = true;
        }
    }

    fn source(&self, design: Design, work: &mut Work) -> Result<(Site, View)> {
        let current = self.w.as_ref().ok_or(Error::Unavailable)?;
        let head = work.read(Site::W, current)?;
        if head.epoch == 2 || design.old_site() == Site::W {
            return Ok((Site::W, head));
        }
        if !self.expired {
            return Err(Error::Expiry);
        }
        match design.old_site() {
            Site::B => {
                let prior = work.read(Site::B, self.b.as_ref().ok_or(Error::Unavailable)?)?;
                if !head.feed.is_empty() || prior.epoch != 1 {
                    return Err(Error::Corrupt);
                }
                Ok((Site::B, prior))
            }
            Site::A => Err(Error::Unavailable),
            Site::W => unreachable!(),
        }
    }

    pub fn recover(&self, design: Design, work: &mut Work) -> Result<View> {
        self.source(design, work).map(|(_, view)| view)
    }

    // One conditional operation at W. For a handoff B includes its sealed prefix.
    pub fn publish(
        &mut self,
        design: Design,
        batch: &[Request],
        work: &mut Work,
    ) -> Result<Vec<Receipt>> {
        if batch.len() > design.width() {
            return Err(Error::Full);
        }
        let (source, view) = self.source(design, work)?;
        let current = self.w.as_mut().unwrap();
        let mut next = match source {
            Site::B => self.b.as_ref().unwrap().clone(),
            Site::W => current.clone(),
            Site::A => unreachable!(),
        };
        let prior = next.0.len();
        let receipts = next.append_to(view, 2, batch)?;
        if next.0.len() != prior {
            if source == Site::B {
                work.imported_bytes += prior;
            }
            work.append(Site::W, next.0.len() - current.0.len());
            *current = next;
        }
        Ok(receipts)
    }
}

// Only an epoch-1 sender has access to A's private journal.
pub fn old_publish(
    design: Design,
    private: &mut Journal,
    reachable: &mut Reachable,
    req: Request,
    work: &mut Work,
) -> Result<Receipt> {
    let site = design.old_site();
    if site != Site::W && reachable.expired {
        return Err(Error::Stale);
    }
    let journal = match site {
        Site::A => private,
        Site::B => reachable.b.as_mut().ok_or(Error::Unavailable)?,
        Site::W => reachable.w.as_mut().ok_or(Error::Unavailable)?,
    };
    let prior = journal.0.len();
    let view = work.read(site, journal)?;
    let receipts = journal.append_to(view, 1, &[req])?;
    work.append(site, journal.0.len() - prior);
    Ok(receipts[0])
}
