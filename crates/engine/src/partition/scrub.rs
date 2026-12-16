//! Plan disjoint units on one fixed prefix. Advance in order only after all workers join.
use super::*;
use sha2::{Digest, Sha256};
use std::{thread, time::Instant};

const TURN_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone, Copy, Default)]
pub(crate) struct ScrubCursor {
    routes: Option<Routes>,
    pub at: MirrorCursor,
    pub fingerprint: [u8; 32],
    census: Option<extent::Census>,
}

pub(crate) struct ScrubStep {
    pub cursor: ScrubCursor,
    pub bill: CodeRepairReport,
    pub route_bytes: u64,
    pub record_bytes: u64,
    pub elapsed: u64,
}

pub(crate) struct ScrubTurn {
    pub steps: Vec<ScrubStep>,
    pub lanes: usize,
    pub bytes: u64,
}

struct Job {
    unit: extent::Unit,
    start: MirrorCursor,
    cursor: ScrubCursor,
    route_bytes: u64,
}

struct Sweep<'a> {
    tier: &'a Tier,
    routes: Routes,
    target: TierInfo,
    held: Option<u8>,
    returning: bool,
}

impl ScrubCursor {
    fn advance(&mut self, unit: &extent::Unit, id: StoreId) -> Result<()> {
        for (loc, (key, _)) in unit.locs.iter().zip(&unit.records) {
            self.at.bytes = self
                .at
                .bytes
                .checked_add(loc.len() as u64)
                .ok_or(Error::Corrupt("scrub bytes overflow"))?;
            self.at.ranges = self
                .at
                .ranges
                .checked_add(1)
                .ok_or(Error::Corrupt("scrub ranges overflow"))?;
            self.at.through = *key;
            let mut hash = Sha256::new();
            hash.update(self.fingerprint);
            hash.update(id.0);
            hash.update(key.to_be_bytes());
            hash.update(loc.encode());
            if let Some(span) = loc.extent {
                hash.update(span.encode());
                self.census
                    .as_mut()
                    .ok_or(Error::Corrupt("untracked extent"))?
                    .add(*loc)?;
            }
            self.fingerprint = hash.finalize().into();
        }
        Ok(())
    }
}

fn load(read: &ReadTransaction) -> Result<Routes> {
    marker(&read.open_table(METADATA).storage()?)?.ok_or(Error::Corrupt("lost scrub routes"))
}

impl Sweep<'_> {
    fn plan(
        &self,
        read: &ReadTransaction,
        mut cursor: ScrubCursor,
        batch: usize,
    ) -> Result<(Vec<Job>, u64)> {
        let packs = read.open_table(PACKS).storage()?;
        let mut jobs = Vec::new();
        let from = cursor.at;
        if cursor.routes.is_none() {
            cursor.routes = Some(self.routes);
            cursor.census = self.routes.extent.map(|c| extent::Census {
                width: c.width,
                ..Default::default()
            });
        }
        let width = self.routes.extent.map_or(1, |c| c.width);
        let bound = crate::tier::EXTENT_BYTES
            .max(crate::frame::MAX_STORED_BYTES + 80 + 4 * MAX_ROWS) as u64;
        while jobs.len() < batch
            && cursor.at.through < self.target.through
            && cursor.at.ranges - from.ranges + width as u64 <= 256
            && cursor.at.bytes - from.bytes + bound <= TURN_BYTES
        {
            let start = cursor.at;
            let unit = extent::Unit::read(&packs, &self.routes, start.through, width)?
                .ok_or(Error::Corrupt("oversize scrub unit"))?;
            cursor.advance(&unit, self.target.store_id)?;
            let route_bytes = if start.through == 0 {
                self.routes.encode().len() as u64
            } else {
                0
            };
            jobs.push(Job {
                unit,
                start,
                cursor,
                route_bytes,
            });
        }
        if jobs.is_empty() {
            return Err(Error::Corrupt("invalid scrub batch"));
        }
        Ok((jobs, cursor.at.bytes - from.bytes))
    }

    fn process(&self, read: &ReadTransaction, job: &Job) -> Result<ScrubStep> {
        let start = Instant::now();
        let (group, withhold) = if self.returning {
            (self.held, None)
        } else {
            (None, self.held)
        };
        let mut bill = CodeRepairReport::empty(self.target, job.start.through, group, withhold);
        if self.tier.reflink_repair() {
            bill.reflink = Some(ReflinkWork::default());
        }
        self.tier.check_binding()?;
        let pool = self
            .tier
            .pool()
            .filter(|_| self.tier.coded())
            .ok_or(Error::Invalid("code scrub requires --tier-code"))?;
        let at = job
            .unit
            .repair(read, &self.routes, pool, &mut bill, job.start, true)?;
        self.tier.check_binding()?;
        let expected = job.cursor.at;
        if at.through != expected.through
            || at.bytes != expected.bytes
            || at.ranges != expected.ranges
        {
            return Err(Error::Corrupt("scrub extent disagrees with prefix"));
        }
        bill.through = at.through;
        bill.scanned_ranges = job.unit.locs.len() as u64;
        Ok(ScrubStep {
            cursor: job.cursor,
            bill,
            route_bytes: job.route_bytes,
            record_bytes: job.unit.records.iter().map(|r| r.1.len() as u64).sum(),
            elapsed: u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX),
        })
    }

    fn execute(
        &self,
        read: &ReadTransaction,
        jobs: &[Job],
        lanes: usize,
    ) -> Result<Vec<ScrubStep>> {
        if lanes == 1 {
            return jobs.iter().map(|job| self.process(read, job)).collect();
        }
        thread::scope(|scope| {
            let mut workers = Vec::with_capacity(lanes);
            for i in 0..lanes {
                let worker = thread::Builder::new()
                    .name(format!("qoredb-scrub-{i}"))
                    .spawn_scoped(scope, move || {
                        (i..jobs.len())
                            .step_by(lanes)
                            .map(|j| self.process(read, &jobs[j]).map(|s| (j, s)))
                            .collect::<Result<Vec<_>>>()
                    })?;
                workers.push(worker);
            }
            let mut results = Vec::with_capacity(jobs.len());
            for worker in workers {
                results.extend(
                    worker
                        .join()
                        .map_err(|_| Error::Storage("scrub worker panicked".into()))??,
                );
            }
            results.sort_unstable_by_key(|r| r.0);
            Ok(results.into_iter().map(|r| r.1).collect())
        })
    }

    fn finish(&self, read: &ReadTransaction, step: &mut ScrubStep) -> Result<()> {
        let cursor = step.cursor;
        if cursor.at.through != self.target.through {
            return Ok(());
        }
        self.tier
            .pool()
            .expect("coded scrub")
            .check_scrub_members()?;
        let last = load(read)?;
        step.route_bytes += last.encode().len() as u64;
        let end = last.external.ok_or(Error::Corrupt("lost scrub target"))?;
        let target = self.routes.external.expect("fixed scrub target");
        if cursor.at.ranges != target.partitions
            || cursor.at.bytes != self.target.file_bytes
            || cursor.census != self.routes.extent
            || end.id != target.id
            || end.through < target.through
            || end.partitions < target.partitions
            || end.bytes < target.bytes
            || (end.through == target.through
                && (end != target
                    || last.placement != self.routes.placement
                    || last.extent != self.routes.extent))
        {
            return Err(Error::Corrupt("scrub coverage changed"));
        }
        Ok(())
    }
}

impl Store {
    #[cfg(test)]
    pub(crate) fn scrub_step(
        &self,
        cursor: ScrubCursor,
        held: Option<u8>,
        returned: Option<&Tier>,
    ) -> Result<ScrubStep> {
        Ok(self
            .scrub_batch(cursor, held, returned, 1, 1)?
            .steps
            .pop()
            .expect("one unit"))
    }

    pub(crate) fn scrub_batch(
        &self,
        cursor: ScrubCursor,
        held: Option<u8>,
        returned: Option<&Tier>,
        batch: usize,
        lanes: usize,
    ) -> Result<ScrubTurn> {
        let tier = returned
            .or(self.tier.as_ref())
            .ok_or(Error::Invalid("missing coded tier"))?;
        self.observe(|| {
            let read = self.db.begin_read().storage()?;
            let routes = match cursor.routes {
                Some(r) => r,
                None => load(&read)?,
            };
            let target = routes::coverage_info(schema::read_info(&read)?, Some(routes))?;
            if cursor.at.through >= target.through {
                return Err(Error::Corrupt("invalid code scrub cursor"));
            }
            let sweep = Sweep {
                tier,
                routes,
                target,
                held,
                returning: returned.is_some(),
            };
            let (jobs, bytes) = sweep.plan(&read, cursor, batch)?;
            let lanes = lanes.min(jobs.len());
            let mut steps = sweep.execute(&read, &jobs, lanes)?;
            sweep.finish(&read, steps.last_mut().expect("nonempty sweep"))?;
            Ok(ScrubTurn {
                steps,
                lanes,
                bytes,
            })
        })
    }
}
