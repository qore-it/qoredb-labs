use super::{Job, Plan, Pressure, Schedule, Wave};

#[derive(Clone, Copy, Default)]
struct Chunk {
    ready: u64,
    by: u64,
    serial: u64,
    hot: u32,
    after: usize,
}

fn chunks(lane: &[Job], start: usize) -> [Chunk; 9] {
    let mut group = [Chunk {
        by: u64::MAX,
        ..Chunk::default()
    }; 9];
    for (i, j) in lane[start..].iter().take(8).enumerate() {
        let prev = group[i];
        group[i + 1] = Chunk {
            ready: prev.ready.max(j.ready_ns),
            by: prev.by.min(j.by_ns),
            serial: prev.serial + j.serial_ns,
            hot: prev.hot + u32::from(j.hot),
            after: prev.after.max(j.after_other as usize),
        };
    }
    group
}

struct Edge {
    to: usize,
    ready: u64,
    by: u64,
    serial: u64,
}

struct Node {
    cut: [usize; 2],
    ticket: bool,
    edges: Vec<Edge>,
}

pub(super) struct Space<'a> {
    plan: &'a Plan,
    nodes: Vec<Node>,
    pressure: Pressure,
}

fn ticket([x, y]: &[Vec<Job>; 2], a: usize, b: usize) -> bool {
    (a == 0 || b == y.len() || x[a - 1].at_ns < y[b].at_ns)
        && (b == 0 || a == x.len() || y[b - 1].at_ns <= x[a].at_ns)
}

impl<'a> Space<'a> {
    pub fn new(plan: &'a Plan) -> Self {
        let pressure = Pressure::new(plan);
        let [x, y] = &plan.lanes;
        let mut nodes = Vec::with_capacity((x.len() + 1) * (y.len() + 1));
        let stride = y.len() + 1;
        let width = plan.width as usize;
        for a in 0..=x.len() {
            let left = chunks(x, a);
            for b in 0..=y.len() {
                let right = chunks(y, b);
                let mut edges = Vec::new();
                for (i, l) in left.iter().enumerate().take(width.min(x.len() - a) + 1) {
                    if l.after > b || l.hot > 1 {
                        break;
                    }
                    for (j, r) in right
                        .iter()
                        .enumerate()
                        .take((width - i).min(y.len() - b) + 1)
                    {
                        if r.after > a || l.hot + r.hot > 1 {
                            break;
                        }
                        if i + j == 0 {
                            continue;
                        }
                        edges.push(Edge {
                            to: (a + i) * stride + b + j,
                            ready: l.ready.max(r.ready),
                            by: l.by.min(r.by),
                            serial: l.serial + r.serial,
                        });
                    }
                }
                nodes.push(Node {
                    cut: [a, b],
                    ticket: ticket(&plan.lanes, a, b),
                    edges,
                });
            }
        }
        Self {
            plan,
            nodes,
            pressure,
        }
    }

    // An earlier completion of the same two prefixes dominates every later
    // one: it may wait, and the pending byte debit depends only on the cut.
    fn solve(&self, step: u64, cap: u64, locked: bool, trace: bool) -> Option<Schedule> {
        let last = self.nodes.len() - 1;
        let mut earliest = vec![u64::MAX; last + 1];
        let mut route = if trace {
            vec![(0, 0); last + 1]
        } else {
            vec![]
        };
        earliest[0] = 0;
        for (id, node) in self.nodes.iter().enumerate() {
            let t = earliest[id];
            if t == u64::MAX {
                continue;
            }
            let expiry = self.pressure.until(node.cut, cap);
            for e in &node.edges {
                if locked && !self.nodes[e.to].ticket {
                    continue;
                }
                let start = t.max(e.ready);
                let end = start + self.plan.duration(step, e.serial);
                if end <= e.by.min(expiry) && end < earliest[e.to] {
                    earliest[e.to] = end;
                    if trace {
                        route[e.to] = (id, start);
                    }
                }
            }
        }
        if earliest[last] == u64::MAX {
            return None;
        }
        let mut schedule = Schedule {
            step_ns: step,
            peak_bytes: 0,
            end_ns: earliest[last],
            waves: vec![],
        };
        if trace {
            let mut cursor = last;
            while cursor != 0 {
                let (previous, start_ns) = route[cursor];
                let cut = self.nodes[previous].cut;
                let end_ns = earliest[cursor];
                let take = std::array::from_fn(|i| (self.nodes[cursor].cut[i] - cut[i]) as u32);
                schedule.peak_bytes = schedule.peak_bytes.max(self.pressure.held(cut, end_ns));
                schedule.waves.push(Wave {
                    take,
                    start_ns,
                    end_ns,
                });
                cursor = previous;
            }
            schedule.waves.reverse();
        }
        Some(schedule)
    }

    pub fn max_step(&self, locked: bool) -> Option<Schedule> {
        let feasible = |step| {
            self.solve(step, self.plan.hold_bytes, locked, false)
                .is_some()
        };
        if !feasible(0) {
            return None;
        }
        let mut lo = 0;
        let mut hi = self.plan.frame_ns;
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if feasible(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        self.solve(lo, self.plan.hold_bytes, locked, true)
    }

    pub fn min_hold(&self) -> Option<u64> {
        let feasible = |cap| self.solve(self.plan.probe_ns, cap, false, false).is_some();
        let mut lo = 0;
        let mut hi = self.pressure.arrivals.last()?.1;
        if !feasible(hi) {
            return None;
        }
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if feasible(mid) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        Some(hi)
    }
}
