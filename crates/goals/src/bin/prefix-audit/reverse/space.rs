//! Reverse scheduling of one wave and the inherited pressure clock.

use super::model::{Corner, INF, MAX_JOBS, Mode, Spec, covers, span};
use qoredb_goals::envelope::Plan;

pub(super) struct Chunk {
    lane0: [Spec; MAX_JOBS],
    lane1: [Spec; MAX_JOBS],
    n0: usize,
    n1: usize,
    work: u64,
    deadline: u64,
    ready: u64,
    hot: bool,
    first_bulk: bool,
    gate_at: [bool; MAX_JOBS],
    joint_at: [bool; MAX_JOBS],
}

/// One admissible reverse label before the inherited suffix caps are applied.
struct Bound {
    c: u64,
    hot: Option<u64>,
    bulk: Option<u64>,
}

pub(super) struct Space<'a> {
    plan: &'a Plan,
    mode: Mode,
    pub(super) width: usize,
    s: u64,
    arrivals: Vec<(u64, u64)>,
    freed0: Vec<u64>,
    freed1: Vec<u64>,
    pub(super) hot_before: Vec<u32>,
}

fn scaled(ns: u64, reserve: u32) -> u64 {
    let value = u128::from(ns) * 100;
    let budget = u128::from(100 - reserve);
    u64::try_from(value.div_ceil(budget)).unwrap_or(INF)
}

impl<'a> Space<'a> {
    pub(super) fn new(plan: &'a Plan, mode: Mode, step: u64) -> Self {
        let [lane0, lane1] = &plan.lanes;
        let mut arrivals: Vec<(u64, u64)> = Vec::with_capacity(lane0.len() + lane1.len());
        for job in lane0.iter().chain(lane1) {
            arrivals.push((job.at_ns, job.held_bytes));
        }
        arrivals.sort_unstable_by_key(|&(at, _)| at);
        let mut total = 0u64;
        for (_, bytes) in &mut arrivals {
            total = total.saturating_add(*bytes);
            *bytes = total;
        }
        let freed = |lane: &[qoredb_goals::envelope::Job]| {
            let mut v: Vec<u64> = Vec::with_capacity(lane.len() + 1);
            v.push(0);
            for job in lane {
                v.push(
                    v.last()
                        .copied()
                        .unwrap_or(0)
                        .saturating_add(job.held_bytes),
                );
            }
            v
        };
        let mut hot_before = vec![0u32; lane0.len() + 1];
        for i in 0..lane0.len() {
            hot_before[i + 1] = hot_before[i] + u32::from(lane0[i].hot);
        }
        Self {
            plan,
            mode,
            width: mode.width(plan),
            s: scaled(step, plan.reserve_percent),
            arrivals,
            freed0: freed(lane0),
            freed1: freed(lane1),
            hot_before,
        }
    }

    pub(super) fn limit(&self, cut: [usize; 2], cap: u64) -> u64 {
        let freed = self.freed0[cut[0]].saturating_add(self.freed1[cut[1]]);
        let maximum = freed.saturating_add(cap);
        let index = self
            .arrivals
            .partition_point(|&(_, total)| total <= maximum);
        match self.arrivals.get(index) {
            Some(&(at, _)) => at.min(self.plan.frame_ns),
            None => self.plan.frame_ns,
        }
    }

    pub(super) fn build(&self, cut: [usize; 2], after: [usize; 2]) -> Option<Chunk> {
        let [lane0, lane1] = &self.plan.lanes;
        let (i, j) = (cut[0], cut[1]);
        let (x, y) = (after[0] - i, after[1] - j);
        if x + y == 0 || x + y > self.width {
            return None;
        }
        let mut chunk = Chunk {
            lane0: [Spec::default(); MAX_JOBS],
            lane1: [Spec::default(); MAX_JOBS],
            n0: x,
            n1: y,
            work: 0,
            deadline: self.plan.frame_ns,
            ready: 0,
            hot: false,
            first_bulk: j == 0 && y > 0,
            gate_at: [false; MAX_JOBS],
            joint_at: [false; MAX_JOBS],
        };
        let mut rank = 0u32;
        for (local, job) in lane0[i..i + x].iter().enumerate() {
            let ordinal = self.hot_before[i] + rank;
            let spec = Spec {
                ready: job.ready_ns,
                work: if self.mode == Mode::Free {
                    0
                } else {
                    scaled(job.serial_ns, self.plan.reserve_percent)
                },
            };
            chunk.lane0[local] = spec;
            chunk.work = chunk.work.saturating_add(spec.work);
            chunk.deadline = chunk.deadline.min(job.by_ns);
            chunk.ready = chunk.ready.max(job.ready_ns);
            if job.hot {
                if self.mode.one_hot() && rank > 0 {
                    return None;
                }
                if self.mode.gates() && self.mode.gated(ordinal) {
                    if rank > 0 {
                        return None;
                    }
                    chunk.gate_at[local] = true;
                }
                chunk.hot = true;
                rank += 1;
            }
            match job.after_other {
                0 => {}
                1 => {
                    if j == 0 {
                        return None;
                    }
                    chunk.joint_at[local] = true;
                }
                _ => return None,
            }
        }
        for (local, job) in lane1[j..j + y].iter().enumerate() {
            if job.hot || job.after_other != 0 {
                return None;
            }
            let spec = Spec {
                ready: job.ready_ns,
                work: if self.mode == Mode::Free {
                    0
                } else {
                    scaled(job.serial_ns, self.plan.reserve_percent)
                },
            };
            chunk.lane1[local] = spec;
            chunk.work = chunk.work.saturating_add(spec.work);
            chunk.deadline = chunk.deadline.min(job.by_ns);
            chunk.ready = chunk.ready.max(job.ready_ns);
        }
        Some(chunk)
    }

    /// Latest effective release of one special worker job that still permits
    /// preparation to finish by `cap`.  The other lane is split before or after
    /// the special job; each side is an independent two-chain schedule.
    fn latest_special(&self, lane0: &[Spec], lane1: &[Spec], at: usize, cap: u64) -> Option<u64> {
        let special = lane0[at];
        let (pre, rest) = lane0.split_at(at);
        let post = &rest[1..];
        let mut best = None;
        for split in 0..=lane1.len() {
            let (before, after) = lane1.split_at(split);
            let mut tail = 0u64;
            for spec in post.iter().chain(after.iter()) {
                tail = tail.saturating_add(spec.work);
            }
            let Some(latest) = cap
                .checked_sub(special.work)
                .and_then(|v| v.checked_sub(tail))
            else {
                continue;
            };
            if latest < special.ready || span(pre, before) > latest || span(post, after) > cap {
                continue;
            }
            best = Some(best.map_or(latest, |old: u64| old.max(latest)));
        }
        best
    }

    fn multi_special(&self, chunk: &Chunk, cap: u64) -> Vec<(Option<u64>, Option<u64>)> {
        let mut raw = Vec::new();
        let mut order = [(0u8, 0usize); MAX_JOBS];
        Self::walk(chunk, 0, 0, &mut order, cap, &mut raw);
        let mut kept: Vec<(Option<u64>, Option<u64>)> = Vec::new();
        for (hot, bulk) in raw {
            if kept.iter().any(|&(h, b)| covers(h, hot) && covers(b, bulk)) {
                continue;
            }
            kept.retain(|&(h, b)| !(covers(hot, h) && covers(bulk, b)));
            kept.push((hot, bulk));
        }
        kept
    }

    fn walk(
        chunk: &Chunk,
        i: usize,
        j: usize,
        order: &mut [(u8, usize); MAX_JOBS],
        cap: u64,
        out: &mut Vec<(Option<u64>, Option<u64>)>,
    ) {
        let used = i + j;
        if i == chunk.n0 && j == chunk.n1 {
            let mut before = 0u64;
            let mut hot = None;
            let mut bulk = None;
            for &(lane, at) in &order[..used] {
                let spec = if lane == 0 {
                    chunk.lane0[at]
                } else {
                    chunk.lane1[at]
                };
                let tail = chunk.work.saturating_sub(before);
                if spec.ready.saturating_add(tail) > cap {
                    return;
                }
                if lane == 0 && (chunk.gate_at[at] || chunk.joint_at[at]) {
                    let bound = cap - tail;
                    if chunk.gate_at[at] {
                        hot = Some(hot.map_or(bound, |h: u64| h.min(bound)));
                    }
                    if chunk.joint_at[at] {
                        bulk = Some(bulk.map_or(bound, |b: u64| b.min(bound)));
                    }
                }
                before = before.saturating_add(spec.work);
            }
            out.push((hot, bulk));
            return;
        }
        if i < chunk.n0 {
            order[used] = (0, i);
            Self::walk(chunk, i + 1, j, order, cap, out);
        }
        if j < chunk.n1 {
            order[used] = (1, j);
            Self::walk(chunk, i, j + 1, order, cap, out);
        }
    }

    /// Reverse scheduling of one wave under its allowed close.
    fn bounds(&self, chunk: &Chunk, close: u64) -> Option<Vec<Bound>> {
        let mode = self.mode;
        let s = self.s;
        let work = chunk.work;
        if mode.late() {
            let start = close.checked_sub(s).and_then(|v| v.checked_sub(work))?;
            if chunk.ready > start {
                return None;
            }
            // Cut gates hot work, but non-overlap already dominates that clock.
            let bulk = if chunk.joint_at[..chunk.n0].iter().any(|&v| v) {
                Some(start)
            } else {
                None
            };
            return Some(vec![Bound {
                c: start,
                hot: None,
                bulk,
            }]);
        }
        let cap = close.checked_sub(s)?;
        if cap < work {
            return None;
        }
        let c = if mode.overlap() {
            close.checked_sub(s.max(work))?
        } else {
            cap.checked_sub(work)?
        };
        let mut special = Vec::new();
        for at in 0..chunk.n0 {
            if chunk.gate_at[at] || chunk.joint_at[at] {
                special.push(at);
            }
        }
        if special.is_empty() {
            if span(&chunk.lane0[..chunk.n0], &chunk.lane1[..chunk.n1]) > cap {
                return None;
            }
            return Some(vec![Bound {
                c,
                hot: None,
                bulk: None,
            }]);
        }
        if special.len() == 1 {
            let at = special[0];
            let latest =
                self.latest_special(&chunk.lane0[..chunk.n0], &chunk.lane1[..chunk.n1], at, cap)?;
            return Some(vec![Bound {
                c,
                hot: chunk.gate_at[at].then_some(latest),
                bulk: chunk.joint_at[at].then_some(latest),
            }]);
        }
        let mut out = Vec::new();
        for (hot, bulk) in self.multi_special(chunk, cap) {
            out.push(Bound { c, hot, bulk });
        }
        if out.is_empty() { None } else { Some(out) }
    }

    pub(super) fn transit(
        &self,
        chunk: &Chunk,
        corner: &Corner,
        limit: u64,
        cut: [usize; 2],
    ) -> Vec<Corner> {
        let mode = self.mode;
        let mut close = limit.min(chunk.deadline).min(corner.c);
        if mode.gates() && chunk.hot && corner.h != INF {
            match corner.h.checked_sub(mode.gap()) {
                Some(v) => close = close.min(v),
                None => return Vec::new(),
            }
        }
        if chunk.first_bulk {
            close = close.min(corner.b);
        }
        let Some(bounds) = self.bounds(chunk, close) else {
            return Vec::new();
        };
        let joint = chunk.joint_at[..chunk.n0].iter().any(|&v| v);
        let has_hot = mode.gates() && self.hot_before[cut[0]] > 0;
        let mut out = Vec::with_capacity(bounds.len());
        for bound in bounds {
            let mut c = Corner {
                c: bound.c,
                h: INF,
                b: INF,
            };
            if has_hot {
                if chunk.hot {
                    if let Some(hot) = bound.hot {
                        c.h = hot;
                    }
                } else {
                    c.h = corner.h;
                }
            }
            if cut[1] > 0 {
                c.b = corner.b.min(bound.c);
                if joint && let Some(bulk) = bound.bulk {
                    c.b = c.b.min(bulk);
                }
            }
            out.push(c);
        }
        out
    }
}
