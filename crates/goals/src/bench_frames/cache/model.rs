//! Small-list simulator, independent of the engine's cache and its counters.
use super::*;
use std::collections::{BTreeSet, VecDeque};

#[derive(Clone, Copy)]
struct Access {
    position: usize,
    range: usize,
    width: usize,
    selected: u64,
    object: u64,
}

impl Access {
    fn cost(self) -> u64 {
        116 + 36 * self.width as u64
    }
}

#[derive(Default, Serialize)]
pub(super) struct Model {
    pub hits: u64,
    pub misses: u64,
    pub admissions: u64,
    pub evictions: u64,
    pub promotions: u64,
    pub demotions: u64,
    pub singletons: u64,
    pub oversized: u64,
    pub resident_bytes: u64,
    pub protected_bytes: u64,
    pub resident_ranges: u64,
    pub protected_ranges: u64,
    pub saved_bytes: u64,
    pub read_bytes: u64,
}

impl Model {
    pub fn check(&self, s: &CacheStatus) -> Result<()> {
        ensure(
            s.hits == self.hits
                && s.misses == self.misses
                && s.admissions == self.admissions
                && s.evictions == self.evictions
                && s.promotions == self.promotions
                && s.demotions == self.demotions
                && s.singletons == self.singletons
                && s.oversized == self.oversized
                && s.races == 0
                && s.resident_bytes == self.resident_bytes
                && s.protected_bytes == self.protected_bytes
                && s.resident_ranges == self.resident_ranges
                && s.protected_ranges == self.protected_ranges
                && s.saved_bytes == self.saved_bytes,
            "transient cache state differs from independent replay",
        )
    }
}

#[derive(Serialize)]
pub(super) struct Trace {
    pub name: &'static str,
    pub positions: Vec<usize>,
    pub hit: Vec<bool>,
    pub auto: Model,
    pub lru: Model,
    pub segmented: Model,
    pub unlimited_bytes: u64,
    pub whole_bytes: u64,
    pub frame_bytes: u64,
    pub frame_with_backfill_bytes: u64,
}

#[derive(Default)]
struct Queue(VecDeque<(usize, u64, usize)>);

impl Queue {
    fn take(&mut self, range: usize) -> bool {
        if let Some(i) = self.0.iter().position(|(id, ..)| *id == range) {
            self.0.remove(i);
            true
        } else {
            false
        }
    }

    fn bytes(&self) -> u64 {
        self.0.iter().map(|(_, bytes, _)| bytes).sum()
    }
}

enum Policy {
    Lru,
    Segmented,
    Adaptive,
}

fn simulate(trace: &[Access], bytes: u64, policy: Policy) -> (Model, Vec<bool>) {
    let mut state = Model::default();
    let mut hit = Vec::new();
    let (mut recent, mut protected) = (Queue::default(), Queue::default());
    let mut victims: VecDeque<(usize, usize)> = VecDeque::new();
    for (step, &a) in trace.iter().enumerate() {
        let item = (a.range, a.cost(), step);
        let hot = protected.take(a.range);
        let found = hot || recent.take(a.range);
        hit.push(found);
        if found {
            state.hits += 1;
            state.read_bytes += a.selected;
            state.saved_bytes += a.object - a.selected;
            if matches!(policy, Policy::Lru) {
                recent.0.push_back(item);
                continue;
            }
            state.promotions += u64::from(!hot);
            protected.0.push_back(item);
            while protected.bytes() > bytes * 3 / 4 {
                recent
                    .0
                    .push_back(protected.0.pop_front().expect("protected entry"));
                state.demotions += 1;
            }
        } else {
            state.read_bytes += a.object;
            state.misses += 1;
            if a.width == 1 {
                state.singletons += 1;
                continue;
            }
            if a.cost() > bytes {
                state.oversized += 1;
                continue;
            }
            let returned = victims
                .iter()
                .position(|e| e.0 == a.range)
                .and_then(|i| victims.remove(i));
            let mut stale = returned
                .zip(protected.0.front())
                .is_some_and(|(v, old)| v.1 > old.2);
            while recent.bytes() + protected.bytes() + a.cost() > bytes {
                if stale || recent.0.is_empty() {
                    protected.0.pop_front().expect("eviction victim");
                    state.demotions += 1;
                    stale = false;
                } else {
                    let (id, ..) = recent.0.pop_front().expect("probation entry");
                    if matches!(policy, Policy::Adaptive) {
                        victims.push_back((id, step));
                    }
                }
                state.evictions += 1;
            }
            state.admissions += 1;
            recent.0.push_back(item);
        }
        while victims.len() > protected.0.len() {
            victims.pop_front();
        }
    }
    state.protected_ranges = protected.0.len() as u64;
    state.resident_ranges = state.protected_ranges + recent.0.len() as u64;
    state.protected_bytes = protected.bytes();
    state.resident_bytes = state.protected_bytes + recent.bytes();
    (state, hit)
}

fn plan(name: &'static str, trace: Vec<Access>, budget: u64, backfill: u64) -> Trace {
    let mut seen = BTreeSet::new();
    let unlimited_bytes = trace
        .iter()
        .map(|a| {
            if seen.insert(a.range) {
                a.object
            } else {
                a.selected
            }
        })
        .sum();
    let whole_bytes = trace.iter().map(|a| a.object).sum();
    let frame_bytes = trace.iter().map(|a| a.selected).sum();
    let (auto, hit) = simulate(&trace, budget, Policy::Adaptive);
    let (lru, _) = simulate(&trace, budget, Policy::Lru);
    let (segmented, _) = simulate(&trace, budget, Policy::Segmented);
    Trace {
        name,
        positions: trace.iter().map(|a| a.position).collect(),
        hit,
        auto,
        lru,
        segmented,
        unlimited_bytes,
        whole_bytes,
        frame_bytes,
        frame_with_backfill_bytes: frame_bytes + backfill,
    }
}

pub(super) fn traces(inv: &Inventory, requested: Option<usize>) -> (usize, Vec<Trace>) {
    let mut groups = Vec::new();
    let mut offset = 0;
    for (range, (_, through)) in inv.objects.iter().enumerate() {
        let end = *through as usize;
        let entries: Vec<_> = (offset..end)
            .map(|i| Access {
                position: i + 1,
                range,
                width: end - offset,
                selected: inv.sizes[i].0,
                object: inv.sizes[i].1,
            })
            .collect();
        groups.push(entries);
        offset = end;
    }
    let largest = groups
        .iter()
        .map(|group| group[0].cost() as usize)
        .max()
        .expect("inventory");
    let budget = requested.unwrap_or(2 * largest);
    let n = groups.len();
    let cold = groups.iter().map(|g| g[0]).collect();
    let reuse = groups[0].iter().copied().cycle().take(64).collect();
    let sweep = groups.iter().flatten().rev().copied().collect();
    let mut shifted = Vec::new();
    let mut touched = vec![0; n];
    let mut visit = |i: usize| {
        shifted.push(groups[i][touched[i] % groups[i].len()]);
        touched[i] += 1;
    };
    for hot in [0, n / 2] {
        visit(hot);
        visit(hot);
        for step in 1..n {
            visit((hot + step) % n);
            if step % 2 == 0 || step == n - 1 {
                visit(hot);
            }
        }
    }
    let mut profiles = vec![
        ("cold", cold),
        ("reuse", reuse),
        ("sweep", sweep),
        ("shift", shifted),
    ];
    if n >= 3 {
        let mut alternating = vec![groups[0][0], groups[0][0]];
        for turn in 0..16 {
            for group in &groups[1..3] {
                alternating.push(group[turn % group.len()]);
            }
        }
        profiles.push(("alternate", alternating));
    }
    let slots = budget / largest;
    let warm = slots * 3 / 4;
    if slots > 2 && slots + warm <= n {
        let mut turnover = Vec::new();
        for group in &groups[..warm] {
            turnover.extend([group[0], group[0]]);
        }
        for turn in 0..6 {
            for group in &groups[warm..warm + slots] {
                turnover.push(group[turn % group.len()]);
            }
        }
        profiles.push(("turnover", turnover));
    }
    (
        budget,
        profiles
            .into_iter()
            .map(|(name, t)| plan(name, t, budget as u64, inv.object_bytes))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn access(i: usize) -> Access {
        Access {
            position: 3 * i + 1,
            range: i,
            width: 3,
            selected: 300,
            object: 1000,
        }
    }

    #[test]
    fn protect_a_reused_object_without_free_cold_reads() {
        let trace = plan(
            "shift",
            [0, 0, 1, 2, 0, 2, 3, 2].into_iter().map(access).collect(),
            448,
            4000,
        );
        assert_eq!(
            trace.hit,
            [false, true, false, false, true, true, false, true]
        );
        assert_eq!(trace.auto.read_bytes, 5200);
        assert_eq!((trace.auto.promotions, trace.auto.demotions), (2, 1));
        assert_eq!(trace.unlimited_bytes, 5200);
        assert_eq!(trace.frame_with_backfill_bytes, 6400);
        assert_eq!(trace.lru.read_bytes, 5900);
        assert_eq!(trace.whole_bytes, 8000);
    }

    #[test]
    fn only_realizable_proofs_can_save_bytes() {
        let mut one = access(1);
        one.width = 1;
        let trace = plan("bounds", vec![access(0), one, access(0), one], 223, 2000);
        assert_eq!(trace.auto.read_bytes, 4000);
        assert_eq!(trace.unlimited_bytes, 2600);
        assert_eq!(
            (
                trace.auto.singletons,
                trace.auto.oversized,
                trace.auto.admissions
            ),
            (2, 2, 0)
        );
    }

    #[test]
    fn fresh_working_set_costs_one_retry_not_permanent_churn() {
        let trace = plan(
            "alternate",
            [0, 0, 1, 2, 1, 2, 1, 2].into_iter().map(access).collect(),
            448,
            3000,
        );
        assert_eq!(trace.segmented.hits, 1);
        assert_eq!(trace.auto.hits, 4);
        assert_eq!(trace.lru.hits, 5);
        assert_eq!(trace.lru.read_bytes, trace.unlimited_bytes);
        assert!(trace.auto.read_bytes > trace.lru.read_bytes);
        assert!(trace.auto.read_bytes < trace.segmented.read_bytes);
    }
}
