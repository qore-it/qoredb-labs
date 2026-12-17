use super::*;
use crate::handoff::branches::Image;
use live::Window;

const WINDOW: &str = "learner/v1";

impl Replica {
    pub(super) fn fetch(&mut self, n: u64) -> Result<Value> {
        if n <= self.state.head.slot {
            return self.record(n).map(Value::Record);
        }
        let next = self
            .state
            .accepted
            .as_ref()
            .filter(|p| p.prefix.is_none() && p.next.slot == n)
            .ok_or(Failure::Stale)?
            .next
            .clone();
        self.resolve(&self.state.head.clone(), &next)
            .map(Value::Pending)
    }

    pub(in crate::quorum) fn take_index_work(&mut self) -> branches::IndexWork {
        self.view.take_work().1
    }

    pub(in crate::quorum) fn healthy(&self) -> bool {
        !self.failed && !self.state.sealed()
    }

    pub(in crate::quorum) fn identity(&self) -> Result<StoreId> {
        Ok(self.ledger.info()?.store_id)
    }

    pub(in crate::quorum) fn window(&self) -> Result<Option<Window>> {
        self.ledger
            .point(self.ledger.pin(None)?, WINDOW, Selector::Latest)?
            .map(|v| {
                serde_json::from_str(v.operation.payload().ok_or(Failure::Corrupt)?)
                    .map_err(|_| Failure::Corrupt)
            })
            .transpose()
    }

    pub(in crate::quorum) fn set_window(&mut self, cut: &Window) -> Result<()> {
        self.failed = true;
        self.persist(self.state.clone(), vec![row(WINDOW.into(), cut)?])?;
        self.failed = false;
        Ok(())
    }

    pub(in crate::quorum) fn extract(
        &mut self,
        slot: u64,
        image: bool,
    ) -> Result<(Record, Option<Image>)> {
        if image && slot > self.state.head.slot.saturating_sub(self.view.pending()) {
            return Err(Failure::Limit);
        }
        let record = self.record(slot)?;
        if image && matches!(record.command.request.action, branches::Action::Checked(_)) {
            return Err(Failure::Invalid);
        }
        let state = if image {
            Some(self.view.image(slot, &self.head_at(slot)?.digest)?)
        } else {
            None
        };
        Ok((record, state))
    }

    pub(in crate::quorum) fn install_records(
        &mut self,
        run: &[(&Record, Head, Option<&Image>)],
        mut boundary: impl FnMut(bool) -> Result<()>,
        grouped: Option<&mut dyn FnMut(usize) -> crate::Result<()>>,
    ) -> Result<PublicationWork> {
        if self.state.member != 3 || run.is_empty() || run.len() > live::MAX_RUN {
            return Err(Failure::Corrupt);
        }
        let mut entries = Vec::new();
        let mut commands = Vec::new();
        let mut state = self.state.clone();
        for (record, next, image) in run {
            if !distinct(record.votes)
                || record.prior != state.head
                || record.prior.advance(&record.command)? != *next
            {
                return Err(Failure::Corrupt);
            }
            if let Some(image) = image {
                if grouped.is_some() {
                    return Err(Failure::Invalid);
                }
                image.bind_command(
                    record.command.actor,
                    &record.command.request,
                    next.slot,
                    &next.digest,
                )?;
            }
            let data = self
                .bodies
                .stage(&record.prior, &record.command, &mut self.work)?;
            if state.bands.is_some() {
                commands.push((next.clone(), data));
            } else {
                entries.push(row(format!("vote/{}", next.digest), &data)?);
            }
            let cert = Certificate {
                next: next.clone(),
                votes: record.votes,
                image: None,
            };
            entries.push(row(format!("slot/{}", next.slot), &cert)?);
            state.head = next.clone();
        }
        self.failed = true;
        if let Some(seal) = &state.bands {
            let bands = self.bands.as_mut().ok_or(Failure::Corrupt)?;
            state.bands = Some(Box::new(bands.stage(seal, &commands)?));
        }
        boundary(false)?;
        self.persist(state, entries)?;
        boundary(true)?;
        if grouped.is_some() {
            self.view.buffer_publications()?;
        }
        for (record, next, image) in run {
            if let Some(image) = image {
                self.view.install_image(image, next.slot, &next.digest)?;
            } else {
                self.apply(&record.command, next)?;
            }
            let (pin, policy) = self.view.applied();
            if pin.domain != self.state.config.domain
                || pin.through != next.slot
                || policy != next.policy
                || self.view.installed()?.as_ref() != Some(&next.digest)
            {
                return Err(Failure::Corrupt);
            }
            self.work.copied += 1;
        }
        let mut cost = PublicationWork::default();
        if let Some(checkpoint) = grouped {
            self.view
                .install(true, &mut cost, Local::stage_run, checkpoint)?;
            self.view.finish_buffering()?;
            if cost.positions != run.len() as u64
                || cost.catalog_commits != 1
                || self.view.installed()?.as_ref() != Some(&self.state.head.digest)
            {
                return Err(Failure::Corrupt);
            }
        }
        self.failed = false;
        Ok(cost)
    }

    pub(in crate::quorum) fn register(&mut self, state: Status) -> Result<()> {
        if self.failed {
            return Err(Failure::Unavailable);
        }
        self.failed = true;
        self.persist(state, vec![])?;
        self.failed = false;
        Ok(())
    }

    pub(in crate::quorum) fn applied(&mut self, head: &Head) -> Result<()> {
        let (pin, policy) = self.view.applied();
        if self.failed
            || self.state.accepted.is_some()
            || self.state.head != *head
            || pin.domain != self.state.config.domain
            || pin.through != head.slot
            || policy != head.policy
            || self.view.installed()?.as_ref() != Some(&head.digest)
        {
            return Err(Failure::Unknown);
        }
        Ok(())
    }
}
