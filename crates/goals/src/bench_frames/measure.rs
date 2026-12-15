//! Both comparisons use the same charged requests, verification and restart checks.
use super::*;
use crate::check_store::tier_cache::Status as CacheStatus;

pub(super) struct Pass {
    pub name: String,
    pub mode: &'static str,
    pub repetition: usize,
    pub compare_budget: Option<usize>,
    /// One-based position, and whether to expect a positional read.
    pub points: Vec<(usize, bool)>,
    pub expected_bytes: u64,
}

impl Study<'_> {
    fn cache_status(&self, c: &mut Connection, pass: &Pass) -> Result<Option<CacheStatus>> {
        let Some(budget) = pass.compare_budget else {
            return Ok(None);
        };
        let s = CacheStatus::parse(c.tier_cache()?)?;
        let expected = if pass.mode == "auto" {
            budget as u64
        } else {
            0
        };
        ensure(
            s.store_id == self.id.0 && s.mode == pass.mode && s.budget_bytes == expected,
            "wrong cache budget, policy or store",
        )?;
        Ok(Some(s))
    }

    pub(super) fn point_pass(
        &self,
        inv: &Inventory,
        pass: Pass,
    ) -> Result<(Sample, Option<CacheStatus>)> {
        let mode = pass.mode;
        let durable = mode == "frame";
        let root = self
            .case
            .dir
            .join(if durable { "indexed" } else { "source" });
        let budget = pass.compare_budget.filter(|_| mode == "auto");
        let (mut server, mut c) = self.start(&root, &pass.name, mode, true, false, budget)?;
        let open_us = server.readiness().as_micros() as u64;
        let pin = c.pin(Some(inv.transactions))?;
        ensure(
            pin.store_id == self.id
                && pin.branch_id == self.id
                && pin.branch == "main"
                && pin.sequence == inv.transactions,
            "wrong benchmark cut",
        )?;
        if let Some(initial) = self.cache_status(&mut c, &pass)? {
            ensure(
                initial.resident_ranges == 0
                    && initial.hits == 0
                    && initial.misses == 0
                    && initial.build_us == 0,
                "new bind was not cold",
            )?;
        }
        let mut prior = self.status(&mut c, mode, inv)?;
        let coverage = if durable { inv.transactions } else { 0 };
        let proof_size = if durable {
            proof_bytes(inv.ranges, inv.transactions)
        } else {
            Some(0)
        };
        ensure(
            !prior.pending
                && prior.through == coverage
                && Some(prior.proof_bytes) == proof_size
                && prior.built_ranges == 0
                && prior.whole_reads == 0
                && prior.frame_reads == 0,
            "wrong proof coverage or charged work at restart",
        )?;
        let mut times = Vec::with_capacity(pass.points.len());
        for &(pos, frame) in &pass.points {
            let i = pos - 1;
            let key = self.case.plan.entity(0, i);
            let start = Instant::now();
            let result = c.point(&pin, &key)?;
            times.push(micros(start));
            ensure(
                result.is_some_and(|v| {
                    matches_point(&v, self.id, pos as u64, &key, &self.case.plan.payload(0, i))
                }),
                "frame lookup disagrees with generated transaction",
            )?;
            let next = self.status(&mut c, mode, inv)?;
            let (selected, whole) = inv.sizes[i];
            let delta = if frame {
                (1, selected, 0, 0)
            } else {
                (0, 0, 1, whole)
            };
            check_delta(&prior, &next, delta)?;
            prior = next;
        }
        let cached = self.cache_status(&mut c, &pass)?;
        let all = tier::Status::parse(c.tier()?)?;
        ensure(
            all.store_id == self.id.0
                && all.object_reads == pass.points.len() as u64
                && all.object_read_bytes == pass.expected_bytes
                && all.through == inv.transactions
                && all.file_bytes == inv.object_bytes
                && all.moves == 0,
            "tier totals do not include the full per-point charge",
        )?;
        self.case.history(&mut c, self.id, 0, 0)?;
        let after = self.status(&mut c, mode, inv)?;
        let replay = after.whole_bytes.checked_sub(prior.whole_bytes);
        ensure(
            after.frame_reads == prior.frame_reads
                && after.frame_bytes == prior.frame_bytes
                && after.durable() == prior.durable()
                && replay.is_some_and(|n| n >= 2 * inv.object_bytes)
                && self.cache_status(&mut c, &pass)? == cached,
            "feed or audit bypassed whole verification or changed proof state",
        )?;
        self.case.stop(&mut server, &mut c)?;
        let file = root.join("store.qdb").metadata()?;
        let sample = Sample {
            repetition: pass.repetition,
            mode,
            open_us,
            points: summarize("point", &times),
            read_bytes: all.object_read_bytes,
            proof_bytes: prior.proof_bytes,
            audit_and_replay_bytes: replay.expect("checked read delta"),
            catalog_bytes: file.len(),
            allocated_catalog_bytes: file.blocks() * 512,
        };
        Ok((sample, cached))
    }
}
