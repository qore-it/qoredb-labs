use super::*;
use std::time::Instant;

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Publication {
    Pipeline,
    Grouped,
    Suffix,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Projection {
    pub mode: Publication,
    pub head: Head,
    pub durable: u64,
    pub debt: u64,
    pub work: PublicationWork,
}

pub(super) fn micros(t: Instant) -> u64 {
    t.elapsed().as_micros().try_into().unwrap_or(u64::MAX)
}

impl Replica {
    /// Omit derived postings on subsequent local writes. Existing tiles
    /// describe their own format, including after replay or transfer.
    pub fn enable_search_frontier(&mut self) -> Result<()> {
        if self.failed
            || self.state.sealed()
            || self.state.config.design != Design::Complete
            || self.state.member >= 3
            || self.state.accepted.is_some()
            || self.view.pending() != 0
            || self.draft.is_some()
            || self.shadow.is_some()
        {
            return Err(Failure::Invalid);
        }
        Ok(self.view.use_frontier()?)
    }

    pub fn index_work(&self) -> branches::IndexWork {
        self.view.index_work()
    }

    /// Local serving policy only. Voting evidence and the domain are unchanged.
    pub fn use_publication(&mut self, mode: Publication) -> Result<()> {
        if self.failed
            || self.state.sealed()
            || self.publication.is_some()
            || self.state.config.design != Design::Complete
            || self.state.member >= 3
        {
            return Err(Failure::Invalid);
        }
        self.view.buffer_publications()?;
        self.publication = Some(mode);
        self.projection = PublicationWork::default();
        Ok(())
    }

    pub fn projection(&self) -> Result<Projection> {
        let mode = self.publication.ok_or(Failure::Invalid)?;
        if self.failed {
            return Err(Failure::Unavailable);
        }
        let head = self.state.head.clone();
        let durable = self
            .view
            .catalog_info()?
            .head
            .checked_sub(2)
            .ok_or(Failure::Corrupt)?;
        let debt = self.view.pending();
        if durable.checked_add(debt) != Some(head.slot) || debt > MAX_TAIL {
            return Err(Failure::Corrupt);
        }
        Ok(Projection {
            mode,
            head,
            durable,
            debt,
            work: self.view.publication_work(self.projection)?,
        })
    }

    /// Switch the install barrier only at a closed, fully installed prefix.
    pub fn defer_install(&mut self, defer: bool) -> Result<()> {
        if self.state.accepted.is_some()
            || self.state.sealed()
            || self.closure.enabled()
            || !matches!(
                self.publication,
                Some(Publication::Grouped | Publication::Suffix)
            )
            || self.projection()?.debt != 0
        {
            return Err(Failure::Invalid);
        }
        self.publication = Some(if defer {
            Publication::Suffix
        } else {
            Publication::Grouped
        });
        Ok(())
    }

    pub(super) fn admit_publication(&self, n: usize) -> Result<()> {
        let allowance = if self.closure.enabled() {
            MAX_TAIL
        } else {
            MAX_TAIL - tx::MAX_BATCH as u64
        };
        if n > 0
            && self.publication == Some(Publication::Suffix)
            && self.view.pending() + n as u64 > allowance
        {
            return Err(Failure::Limit);
        }
        Ok(())
    }

    // A different voter may have admitted work while this copy was behind.
    pub(super) fn ensure_capacity(&mut self, n: usize) -> Result<()> {
        if n as u64 > MAX_TAIL {
            return Err(Failure::Limit);
        }
        if self.view.pending() + n as u64 > MAX_TAIL {
            self.flush_projection()?;
        }
        Ok(())
    }

    pub(super) fn finish_publication(&mut self, build_us: u64) -> Result<()> {
        let Some(mode) = self.publication else {
            if self.state.catalog.is_some() {
                self.waves.written()?;
            }
            return Ok(());
        };
        if self.view.installed()?.as_ref() != Some(&self.state.head.digest) {
            return Err(Failure::Corrupt);
        }
        self.projection.build_us += build_us;
        if mode != Publication::Suffix {
            self.install_projection(|_| Ok(()))?;
        }
        Ok(())
    }

    /// Flush all currently applied logical positions. An uncertain install
    /// cannot serve again without recovery against the learned ledger.
    pub fn flush_projection(&mut self) -> Result<()> {
        self.flush_with(|_| Ok(()))
    }

    fn flush_with(&mut self, checkpoint: impl FnMut(usize) -> crate::Result<()>) -> Result<()> {
        if self.failed {
            return Err(Failure::Unavailable);
        }
        self.seal_decision()?;
        self.waves.retire();
        if self.view.pending() == 0 {
            return Ok(());
        }
        self.failed = true;
        self.install_projection(checkpoint)?;
        self.failed = false;
        Ok(())
    }

    fn install_projection(
        &mut self,
        checkpoint: impl FnMut(usize) -> crate::Result<()>,
    ) -> Result<()> {
        let mode = self.publication.ok_or(Failure::Invalid)?;
        self.view.install(
            mode != Publication::Pipeline,
            &mut self.projection,
            Local::stage_run,
            checkpoint,
        )?;
        if self.state.catalog.is_some() || self.closure.carry() {
            self.waves.written()?;
        }
        if self.view.installed()?.as_ref() != Some(&self.state.head.digest) {
            return Err(Failure::Corrupt);
        }
        Ok(())
    }
}
