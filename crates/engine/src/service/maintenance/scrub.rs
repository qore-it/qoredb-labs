use super::*;
#[cfg(test)]
mod tests;
use crate::{
    Error, PoolMemberWork, ReflinkWork, TierInfo,
    partition::{ScrubCursor, ScrubStep},
    tier::Tier,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScrubPhase {
    #[default]
    Disabled,
    Idle,
    Scanning,
    Waiting,
    Returning,
    Complete,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct CodeScrubWork {
    pub scanned_ranges: u64,
    pub shard_bytes: u64,
    pub record_bytes: u64,
    pub route_bytes: u64,
    pub pair_checks: u64,
    pub pair_rejections: u64,
    pub members: [PoolMemberWork; 8],
    pub work_us: u64,
    pub max_work_us: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reflink: Option<ReflinkWork>,
}

impl CodeScrubWork {
    fn add(&mut self, step: &ScrubStep, elapsed: u64) {
        let b = &step.bill;
        self.scanned_ranges = self.scanned_ranges.saturating_add(b.scanned_ranges);
        self.shard_bytes = self.shard_bytes.saturating_add(b.shard_bytes);
        self.record_bytes = self.record_bytes.saturating_add(step.record_bytes);
        self.route_bytes = self.route_bytes.saturating_add(step.route_bytes);
        self.pair_checks = self.pair_checks.saturating_add(b.pair_checks);
        self.pair_rejections = self.pair_rejections.saturating_add(b.pair_rejections);
        self.work_us = self.work_us.saturating_add(elapsed);
        self.max_work_us = self.max_work_us.max(elapsed);
        if let Some(work) = b.reflink {
            self.reflink.get_or_insert_default().add(work);
        }
        for (a, w) in self.members.iter_mut().zip(b.members) {
            a.checked = a.checked.saturating_add(w.checked);
            a.missing = a.missing.saturating_add(w.missing);
            a.damaged = a.damaged.saturating_add(w.damaged);
            a.created = a.created.saturating_add(w.created);
            a.repaired = a.repaired.saturating_add(w.repaired);
            a.read_bytes = a.read_bytes.saturating_add(w.read_bytes);
            a.written_bytes = a.written_bytes.saturating_add(w.written_bytes);
            a.readback_bytes = a.readback_bytes.saturating_add(w.readback_bytes);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CodeScrubStatus {
    pub store_id: StoreId,
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub interval_ms: Option<u64>,
    pub phase: ScrubPhase,
    pub held_group: Option<u8>,
    pub target_through: u64,
    pub target_ranges: u64,
    pub through: u64,
    pub ranges: u64,
    pub passes: u64,
    pub verified_through: u64,
    pub verified_ranges: u64,
    pub work: CodeScrubWork,
    pub return_work: CodeScrubWork,
}

impl CodeScrubStatus {
    fn off(t: TierInfo) -> Self {
        Self {
            store_id: t.store_id,
            head: t.head,
            external_through: t.through,
            external_ranges: t.partitions,
            external_bytes: t.file_bytes,
            interval_ms: None,
            phase: ScrubPhase::Disabled,
            held_group: None,
            target_through: 0,
            target_ranges: 0,
            through: 0,
            ranges: 0,
            passes: 0,
            verified_through: 0,
            verified_ranges: 0,
            work: Default::default(),
            return_work: Default::default(),
        }
    }
}

pub(super) struct Progress {
    status: CodeScrubStatus,
    cursor: ScrubCursor,
    returned: Option<Tier>,
    first: Option<[u8; 32]>,
}

impl Progress {
    pub(super) fn published(&mut self) {
        if self.status.phase == ScrubPhase::Idle {
            self.status.phase = ScrubPhase::Scanning;
        }
    }

    pub(super) fn due(&self) -> Option<u64> {
        match self.status.phase {
            ScrubPhase::Scanning | ScrubPhase::Returning => self.status.interval_ms,
            _ => None,
        }
    }

    fn record(&mut self, step: ScrubStep, elapsed: u64) -> Result<()> {
        let s = &mut self.status;
        let returning = s.phase == ScrubPhase::Returning;
        let b = &step.bill;
        if b.store_id != s.store_id
            || b.after != self.cursor.at.through
            || (returning
                && (b.external_through != s.target_through || b.external_ranges != s.target_ranges))
        {
            return Err(Error::Corrupt("coded scrub target changed"));
        }
        if returning && b.through == s.target_through && self.first != Some(step.cursor.fingerprint)
        {
            return Err(Error::Corrupt(
                "return pass changed the coded object inventory",
            ));
        }
        if returning {
            s.return_work.add(&step, elapsed);
        } else {
            s.work.add(&step, elapsed);
        }
        s.target_through = b.external_through;
        s.target_ranges = b.external_ranges;
        self.cursor = step.cursor;
        s.through = self.cursor.at.through;
        s.ranges = self.cursor.at.ranges;
        if s.through == s.target_through {
            self.cursor = ScrubCursor::default();
            if s.held_group.is_some() && !returning {
                self.first = Some(step.cursor.fingerprint);
                s.phase = ScrubPhase::Waiting;
            } else {
                s.passes = s.passes.saturating_add(1);
                s.verified_through = s.through;
                s.verified_ranges = s.ranges;
                if returning {
                    self.returned = None;
                    s.phase = ScrubPhase::Complete;
                }
            }
        }
        Ok(())
    }
}

impl Maintenance {
    #[cfg(test)]
    pub(crate) fn enable_scrub(&mut self, store: &Store, interval_ms: u64) -> Result<()> {
        self.enable_workers(store, interval_ms, 1, 1)
    }

    pub(crate) fn enable_workers(
        &mut self,
        store: &Store,
        interval_ms: u64,
        batch: usize,
        lanes: usize,
    ) -> Result<()> {
        if !(1..=256).contains(&batch) || !(1..=batch.min(8)).contains(&lanes) {
            return Err(Error::Invalid(
                "code scrub requires batch 1..=256 and lanes 1..=min(batch,8)",
            ));
        }
        if !(1..=60_000).contains(&interval_ms) {
            return Err(Error::Invalid(
                "code scrub interval must be 1..=60000 milliseconds",
            ));
        }
        let tier = store
            .tier
            .as_ref()
            .filter(|_| self.tier.is_some())
            .ok_or(Error::Invalid("code scrub requires --tier-code"))?;
        let held_group = tier.prepare_scrub()?;
        let t = store.tier()?;
        let work = CodeScrubWork {
            reflink: tier.reflink_repair().then(ReflinkWork::default),
            ..Default::default()
        };
        let status = CodeScrubStatus {
            work,
            return_work: work,
            interval_ms: Some(interval_ms),
            held_group,
            phase: if t.through == 0 {
                ScrubPhase::Idle
            } else {
                ScrubPhase::Scanning
            },
            target_through: t.through,
            target_ranges: t.partitions,
            ..CodeScrubStatus::off(t)
        };
        let mut w = self.counters();
        w.workers.batch = batch;
        w.workers.lanes = lanes;
        w.scrub = Some(Box::new(Progress {
            status,
            cursor: Default::default(),
            returned: None,
            first: None,
        }));
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn scrub_range(&self, store: &Store) -> Result<()> {
        self.scrub_turn(store)
    }

    pub(super) fn scrub_turn(&self, store: &Store) -> Result<()> {
        let (cursor, held, returned, batch, lanes) = {
            let w = self.counters();
            let p = w.scrub.as_ref().expect("active scrub");
            (
                p.cursor,
                p.status.held_group,
                p.returned.clone(),
                w.workers.batch,
                w.workers.lanes,
            )
        };
        let start = Instant::now();
        let turn = store.scrub_batch(cursor, held, returned.as_ref(), batch, lanes)?;
        let elapsed = micros(start);
        let units = turn.steps.len() as u64;
        let mut w = self.counters();
        let p = w.scrub.as_mut().expect("active scrub");
        for step in turn.steps {
            let us = if units == 1 { elapsed } else { step.elapsed };
            p.record(step, us)?;
        }
        let stats = &mut w.workers;
        stats.units = stats.units.saturating_add(units);
        stats.turns = stats.turns.saturating_add(1);
        stats.max_batch_units = stats.max_batch_units.max(units);
        stats.max_live_lanes = stats.max_live_lanes.max(turn.lanes as u64);
        stats.max_batch_bytes = stats.max_batch_bytes.max(turn.bytes);
        stats.scrub_us = stats.scrub_us.saturating_add(elapsed);
        stats.max_scrub_us = stats.max_scrub_us.max(elapsed);
        Ok(())
    }

    pub(crate) fn code_scrub(&self, store: &Store) -> Result<CodeScrubStatus> {
        let t = store.tier()?;
        let w = self.counters();
        Ok(match &w.scrub {
            Some(p) => CodeScrubStatus {
                head: t.head,
                external_through: t.through,
                external_ranges: t.partitions,
                external_bytes: t.file_bytes,
                ..p.status
            },
            None => CodeScrubStatus::off(t),
        })
    }

    pub(crate) fn return_group(&self, store: &Store, group: u8) -> Result<()> {
        let waiting = |p: &Progress| {
            p.status.phase == ScrubPhase::Waiting && p.status.held_group == Some(group)
        };
        if !self.counters().scrub.as_deref().is_some_and(waiting) {
            return Err(Error::Invalid("not waiting for this coded group"));
        }
        let tier = store
            .tier
            .as_ref()
            .ok_or(Error::Invalid("no coded binding"))?;
        let returned = tier.returned_group(group)?;
        let mut work = self.counters();
        let p = work
            .scrub
            .as_deref_mut()
            .filter(|p| waiting(p))
            .ok_or(Error::Invalid("coded group already returning"))?;
        p.status.phase = ScrubPhase::Returning;
        p.status.through = 0;
        p.status.ranges = 0;
        p.returned = Some(returned);
        self.wakeup.notify_one();
        Ok(())
    }
}
