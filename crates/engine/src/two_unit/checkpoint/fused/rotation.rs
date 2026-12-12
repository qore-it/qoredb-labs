use std::time::Instant;

use serde::Serialize;

use super::super::{Checkpoint, State, disk};
use super::recovery::Recovered;
#[cfg(test)]
use super::{FusedCrash, reach};
use super::{FusedStore, Root, load_view, pages, recovery};
use crate::{Error, Result};

/// Work charged to the latest completed indexed rotation.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct IndexedCheckpointWork {
    pub logical_image_bytes: u64,
    pub changed_pages: u64,
    pub map_reads: u64,
    pub map_blocks_written: u64,
    pub data_blocks_written: u64,
    pub construction_read_bytes: u64,
    pub written_bytes: u64,
    pub prepare_checkpoint_read_bytes: u64,
    pub prepare_lane_read_bytes: u64,
    pub reopen_checkpoint_read_bytes: u64,
    pub reopen_lane_read_bytes: u64,
    pub elapsed_ns: u64,
}

impl FusedStore {
    /// `None` for flat checkpoints, bootstrap, no-op or failed rotation.
    pub fn checkpoint_work(&self) -> Option<IndexedCheckpointWork> {
        self.checkpoint_work
    }

    /// Rolls the checkpoint anchors without reclaiming referenced payload.
    pub fn checkpoint(&mut self) -> Result<()> {
        let started = self.root_state.indexed.then(Instant::now);
        self.checkpoint_work = None;
        let before_info = if started.is_some() {
            Some(self.ready()?.work().checkpoint_read_bytes)
        } else {
            None
        };
        self.info()?;
        let live_reads = match before_info {
            Some(before) => self.ready()?.work().checkpoint_read_bytes - before,
            None => 0,
        };
        let before = self.root_state;
        let disk_view = recovery::load(&self.root, before, &self.lane).inspect_err(|_| {
            self.ready.take();
        })?;
        if disk_view.state.tip != self.state.tip
            || disk_view.state.anchor != self.state.anchor
            || disk_view.state.info != self.state.info
            || disk_view.end != self.end
        {
            self.ready.take();
            return Err(Error::Corrupt("fused disk view differs from the live head"));
        }
        let base = disk_view.replay.base;
        if self.state.tip != 0 && self.state.tip == before.state.tip && base == before.state.newest
        {
            return Ok(());
        }
        let generation = self
            .state
            .newest
            .generation
            .checked_add(1)
            .ok_or(Error::Limit("checkpoint generation exhausted"))?;
        let (newest, mut work) = self.build_checkpoint(generation, &disk_view, live_reads)?;
        let after = Root {
            state: State {
                newest,
                older: Some(base),
                ..self.state
            },
            floor_end: if base == before.state.newest {
                before.newest_end
            } else {
                before.floor_end
            },
            newest_end: self.end,
            indexed: before.indexed,
        };
        let recovered = recovery::load(&self.root, after, &self.lane)?;
        if recovered.replay.base != newest {
            return Err(Error::Corrupt("new fused checkpoint is not usable"));
        }
        let ready = load_view(&self.root, self.options, &self.lane, recovered)?;
        #[cfg(test)]
        reach(FusedCrash::BeforeCheckpoint);
        self.ready.take();
        after.publish(&self.root)?;
        #[cfg(test)]
        reach(FusedCrash::AfterCheckpoint);
        self.root_state = after;
        self.state = after.state;
        if !before.indexed {
            disk::prune_checkpoints(&self.root, before.state, after.state).map_err(|error| {
                Error::OutcomeUnknown(format!("fused checkpoint pruning: {error}"))
            })?;
        }
        if let (Some(work), Some(started)) = (&mut work, started) {
            let ready_work = ready.work();
            work.reopen_checkpoint_read_bytes = ready_work.checkpoint_read_bytes;
            work.reopen_lane_read_bytes = ready_work.verified_lane_bytes;
            work.elapsed_ns = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
        }
        self.checkpoint_work = work;
        self.ready = Some(ready);
        Ok(())
    }

    fn build_checkpoint(
        &self,
        generation: u64,
        disk_view: &Recovered,
        live_reads: u64,
    ) -> Result<(Checkpoint, Option<IndexedCheckpointWork>)> {
        let image = &disk_view.replay.image;
        if !self.root_state.indexed {
            let checkpoint = disk::write_checkpoint(
                &self.root,
                generation,
                self.state.tip,
                self.state.anchor,
                image,
            )?;
            return Ok((checkpoint, None));
        }
        let prepared = disk_view.replay.work;
        let prepare_checkpoint_read_bytes =
            live_reads + prepared.checkpoint_read_bytes + image.base_read_bytes();
        let delta = image.checkpoint_delta()?;
        let built = pages::append(
            &self.root,
            disk_view.replay.base,
            generation,
            self.state.tip,
            self.state.anchor,
            &delta,
        )?;
        let work = IndexedCheckpointWork {
            logical_image_bytes: built.check.len,
            changed_pages: delta.changes.len() as u64,
            map_reads: built.map_reads,
            map_blocks_written: built.map_blocks_written,
            data_blocks_written: built.data_blocks_written,
            construction_read_bytes: built.read_bytes + delta.boundary_read_bytes,
            written_bytes: built.written_bytes,
            prepare_checkpoint_read_bytes,
            prepare_lane_read_bytes: prepared.verified_lane_bytes,
            ..IndexedCheckpointWork::default()
        };
        Ok((built.check, Some(work)))
    }
}
