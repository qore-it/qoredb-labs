use super::*;
use crate::handoff::branches::Image;
use live::Window;

const WINDOW: &str = "learner/v1";

impl Replica {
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
        let record = self.record(slot)?;
        let state = if image {
            Some(self.view.image(slot, &self.head_at(slot)?.digest)?)
        } else {
            None
        };
        Ok((record, state))
    }

    pub(in crate::quorum) fn install_record(
        &mut self,
        record: &Record,
        next: &Head,
        image: Option<&Image>,
    ) -> Result<()> {
        if !distinct(record.votes) || self.state.member != 3 {
            return Err(Failure::Corrupt);
        }
        if let Some(image) = image {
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
        let certificate = Certificate {
            next: next.clone(),
            votes: record.votes,
        };
        let entries = vec![
            row(format!("vote/{}", next.digest), &data)?,
            row(format!("slot/{}", next.slot), &certificate)?,
        ];
        // A crash after this commit is one projection replay, never a new vote.
        self.failed = true;
        self.persist(
            Status {
                head: next.clone(),
                ..self.state.clone()
            },
            entries,
        )?;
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
        self.failed = false;
        Ok(())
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
