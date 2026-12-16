use super::*;
use std::collections::VecDeque;

const CAPACITY: usize = 4096;

#[derive(Default)]
pub(super) struct Recent {
    positions: VecDeque<u64>,
    observations: u64,
}

impl Recent {
    fn observe(&mut self, position: u64) {
        if self.positions.len() == CAPACITY {
            self.positions.pop_front();
        }
        self.positions.push_back(position);
        self.observations = self.observations.saturating_add(1);
    }
}

#[derive(Debug, Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct PackingPlanStatus {
    pub store_id: StoreId,
    pub head: u64,
    pub through: u64,
    pub mode: FramePacking,
    pub capacity: u64,
    pub observations: u64,
    pub resident: u64,
    pub evicted: u64,
    pub batches: u64,
    pub transactions: u64,
    pub candidates: u64,
    pub selected: u64,
    pub candidate_reads: u64,
    pub selected_reads: u64,
    pub independent_bytes: u64,
    pub output_bytes: u64,
    pub saved_bytes: u64,
    pub greedy_saved_bytes: u64,
    pub optimal_saved_bytes: u64,
    pub read_cost_bytes: u64,
    pub penalty_units: u64,
    pub score_units: u64,
}

impl Maintenance {
    fn recent(&self) -> Option<MutexGuard<'_, Recent>> {
        self.recent
            .as_ref()
            .map(|window| window.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub(crate) fn observe_point(&self, position: u64) {
        if let Some(mut recent) = self.recent() {
            recent.observe(position);
        }
    }

    pub(super) fn recent_hits(&self) -> Vec<u64> {
        self.recent()
            .map(|r| r.positions.iter().copied().collect())
            .unwrap_or_default()
    }

    pub(crate) fn packing_plan(&self, store: &Store) -> Result<PackingPlanStatus> {
        let info = store.partitions()?;
        let (capacity, observations, resident) = self.recent().map_or((0, 0, 0), |r| {
            (CAPACITY as u64, r.observations, r.positions.len() as u64)
        });
        let work = self.counters();
        let disabled = Movement::default();
        let m = if self.packing.plans() {
            &work.movement
        } else {
            &disabled
        };
        let plan = m.plan;
        let saved = plan.independent_bytes - m.moved_bytes;
        Ok(PackingPlanStatus {
            store_id: info.store_id,
            head: info.head,
            through: info.through,
            mode: self.packing,
            capacity,
            observations,
            resident,
            evicted: observations - resident,
            batches: m.batches,
            transactions: m.moved_transactions,
            candidates: plan.candidates,
            selected: m.packing.temporal,
            candidate_reads: plan.candidate_reads,
            selected_reads: plan.selected_reads,
            independent_bytes: plan.independent_bytes,
            output_bytes: m.moved_bytes,
            saved_bytes: saved,
            greedy_saved_bytes: plan.greedy_saved_bytes,
            optimal_saved_bytes: plan.optimal_saved_bytes,
            read_cost_bytes: plan.read_cost_bytes,
            penalty_units: plan.penalty_units,
            score_units: (u128::from(saved) * 8)
                .saturating_sub(plan.penalty_units.into())
                .min(u64::MAX.into()) as u64,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oldest_hits_expire_even_when_the_same_position_is_hit_again() {
        let mut w = Recent::default();
        for _ in 0..CAPACITY {
            w.observe(3);
        }
        for n in 1..=CAPACITY as u64 {
            w.observe(n);
        }
        assert_eq!(w.positions.len(), CAPACITY);
        assert_eq!(w.observations, 2 * CAPACITY as u64);
        assert!(w.positions.into_iter().eq(1..=CAPACITY as u64));
    }
}
