use super::{CheckpointStore, MAX_RECORDS, Ready, State, disk, publish_root, redo};
use crate::error::StorageResult;
use crate::{CommitRequest, Error, Receipt, Result, schema};
use redb::ReadableDatabase;

impl CheckpointStore {
    /// Publishes two new decisions with one durable tip, returning neither receipt early.
    /// Two existing IDs can be replayed; use `commit` for a mixed replay and new request.
    /// An error after staging requires reopening the writer.
    pub fn commit_pair(
        &mut self,
        first: &CommitRequest,
        second: &CommitRequest,
    ) -> Result<[Receipt; 2]> {
        self.commit_pair_with(first, second, false)
    }

    /// Like `commit_pair`, but shares one journal file and directory sync.
    pub fn commit_bundled_pair(
        &mut self,
        first: &CommitRequest,
        second: &CommitRequest,
    ) -> Result<[Receipt; 2]> {
        self.commit_pair_with(first, second, true)
    }

    fn commit_pair_with(
        &mut self,
        first: &CommitRequest,
        second: &CommitRequest,
        bundled: bool,
    ) -> Result<[Receipt; 2]> {
        if first.request_id == second.request_id {
            return Err(Error::Invalid("a pair requires distinct request IDs"));
        }
        match (
            self.has_receipt(&first.request_id)?,
            self.has_receipt(&second.request_id)?,
        ) {
            (true, true) => {
                let store = &mut self.ready.as_mut().ok_or(Error::NeedsRecovery)?.store;
                return Ok([store.commit(first)?, store.commit(second)?]);
            }
            (true, false) | (false, true) => {
                return Err(Error::Invalid(
                    "a pair cannot mix a replay with a new request",
                ));
            }
            (false, false) => {}
        }

        self.reserve_decisions(2)?;
        let mut ready = self.ready.take().ok_or(Error::NeedsRecovery)?;
        let first_receipt = ready.store.commit(first)?;
        let (first_state, first_delta) = self.encode_decision(&mut ready, self.state)?;
        let bundle_first = if bundled {
            Some(first_delta)
        } else {
            disk::persist_delta(&self.root, first_state.tip, &first_delta)?;
            #[cfg(test)]
            super::reach(super::CheckpointCrash::AfterFirstGroupDelta);
            None
        };
        let second_receipt = ready.store.commit(second)?;
        let (after, second_delta) = self.encode_decision(&mut ready, first_state)?;
        if let Some(first_delta) = bundle_first {
            disk::persist_bundle(&self.root, first_state.tip, &first_delta, &second_delta)?;
        } else {
            disk::persist_delta(&self.root, after.tip, &second_delta)?;
        }
        self.publish_staged(after)?;
        self.ready = Some(ready);
        Ok([first_receipt, second_receipt])
    }

    pub(super) fn has_receipt(&self, request_id: &str) -> Result<bool> {
        let read = self.ready()?.store.db.begin_read().storage()?;
        let requests = read.open_table(schema::REQUESTS).storage()?;
        Ok(requests.get(request_id).storage()?.is_some())
    }

    pub(super) fn reserve_decisions(&self, count: u64) -> Result<()> {
        self.ready()?;
        let tail = self.state.tip - self.state.floor().through;
        if count > MAX_RECORDS - tail {
            return Err(Error::Limit("oldest checkpoint has a full replay tail"));
        }
        self.state
            .tip
            .checked_add(count)
            .ok_or(Error::Limit("journal tip exhausted"))?;
        Ok(())
    }

    pub(super) fn stage_decision(&self, ready: &mut Ready, before: State) -> Result<State> {
        let (after, record) = self.encode_decision(ready, before)?;
        disk::persist_delta(&self.root, after.tip, &record)?;
        Ok(after)
    }

    fn encode_decision(&self, ready: &mut Ready, before: State) -> Result<(State, redo::Encoded)> {
        let tip = before
            .tip
            .checked_add(1)
            .ok_or(Error::Limit("journal tip exhausted"))?;
        let info = ready.store.info()?;
        let changes = ready.replay.image.take_changes()?;
        let record = disk::encode_delta(tip, before.anchor, changes, self.journal_encoding)?;
        Ok((
            State {
                info,
                tip,
                anchor: record.anchor,
                ..before
            },
            record,
        ))
    }

    pub(super) fn publish_staged(&mut self, after: State) -> Result<()> {
        #[cfg(test)]
        super::reach(super::CheckpointCrash::BeforeTip);
        publish_root(&self.root, after)?;
        #[cfg(test)]
        super::reach(super::CheckpointCrash::AfterTip);
        self.state = after;
        Ok(())
    }
}
