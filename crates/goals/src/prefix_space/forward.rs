use super::{Clock, GoalError, Model, Schedule, Wave, envelope, invalid};

#[derive(Clone, Copy, Default)]
struct Path {
    clock: Clock,
    parent: usize,
    count: u8,
    mask: u8,
    prepared: u64,
}

#[derive(Clone, Copy, Default)]
struct Cell {
    finish: u64,
    mask: u8,
}

impl Cell {
    fn push(self, ready: u64, work: u64, side: u8) -> Self {
        Self {
            finish: self.finish.max(ready) + work,
            mask: (self.mask << 1) | side,
        }
    }
}

struct Space<'a> {
    model: &'a Model,
    buckets: Vec<Vec<Path>>,
    needs: Vec<(bool, bool)>,
}

fn no_later(a: Clock, b: Clock) -> bool {
    a.end <= b.end && a.hot <= b.hot && a.bulk <= b.bulk
}

impl<'a> Space<'a> {
    fn new(model: &'a Model) -> Self {
        let lane = &model.lanes[0];
        let mut needs = vec![(false, false); lane.len() + 1];
        for i in (0..lane.len()).rev() {
            let j = lane[i];
            needs[i] = (
                if j.hot { j.gate } else { needs[i + 1].0 },
                j.joint || needs[i + 1].1,
            );
        }
        Self {
            model,
            buckets: vec![vec![]; model.expiry.len()],
            needs,
        }
    }

    fn retain(&mut self, after: [usize; 2], s: u64, mut new: Path) -> Result<(), GoalError> {
        let bucket = &mut self.buckets[self.model.id(after)];
        let (hot, bulk) = self.needs[after[0]];
        // Any time before the next buffer is available is equivalent.
        let floor = self.model.start(new.clock, s);
        new.clock.hot = if hot { new.clock.hot.max(floor) } else { 0 };
        new.clock.bulk = if bulk { new.clock.bulk.max(floor) } else { 0 };
        if bucket.iter().any(|p| no_later(p.clock, new.clock)) {
            return Ok(());
        }
        bucket.retain(|p| !no_later(new.clock, p.clock));
        if bucket.len() >= 2048 {
            return Err(invalid("prefix clock frontier exhausted"));
        }
        bucket.push(new);
        Ok(())
    }

    fn extend(
        &mut self,
        cut: [usize; 2],
        t: Clock,
        parent: usize,
        s: u64,
    ) -> Result<(), GoalError> {
        let m = self.model;
        let [left, right] = &m.lanes;
        let [a, b] = cut;
        let mut by = m.expiry[m.id(cut)];
        if t.end + s > by {
            return Ok(());
        }
        let mut grid = [[Cell::default(); 9]; 9];
        grid[0][0].finish = m.start(t, s);
        let mut hot = false;
        let mut release = 0;
        let mut ready = t.end;
        let mut work = 0;
        for i in 0..=m.width.min(left.len() - a) {
            if i > 0 {
                let job = left[a + i - 1];
                let Some(at) = Model::release(job, t, cut, hot) else {
                    break;
                };
                release = at;
                hot |= job.hot;
                by = by.min(job.by);
                ready = ready.max(at);
                work += job.work;
            }
            let mut deadline = by;
            let mut latest = ready;
            let mut total = work;
            for j in 0..=(m.width - i).min(right.len() - b) {
                if i + j == 0 {
                    continue;
                }
                if j > 0 {
                    let job = right[b + j - 1];
                    deadline = deadline.min(job.by);
                    latest = latest.max(job.ready);
                    total += job.work;
                }
                // Earliest last preparation among all legal interleavings of this wave.
                let cell = if m.late {
                    Cell {
                        finish: latest + total,
                        mask: ((1u16 << j) - 1) as u8,
                    }
                } else {
                    let mut best = Cell {
                        finish: u64::MAX,
                        mask: 0,
                    };
                    if i > 0 {
                        best = grid[i - 1][j].push(release, left[a + i - 1].work, 0);
                    }
                    if j > 0 {
                        let y = right[b + j - 1];
                        let other = grid[i][j - 1].push(y.ready, y.work, 1);
                        if other.finish < best.finish {
                            best = other;
                        }
                    }
                    grid[i][j] = best;
                    best
                };
                let end = cell.finish.max(t.end) + s;
                if end <= deadline {
                    let clock = m.next(t, cut, hot, j != 0, end);
                    self.retain(
                        [a + i, b + j],
                        s,
                        Path {
                            clock,
                            parent,
                            count: (i + j) as u8,
                            mask: cell.mask,
                            prepared: cell.finish,
                        },
                    )?;
                }
            }
        }
        Ok(())
    }

    fn run(&mut self, s: u64) -> Result<bool, GoalError> {
        for bucket in &mut self.buckets {
            bucket.clear();
        }
        self.buckets[0].push(Path::default());
        let stride = self.model.lanes[1].len() + 1;
        let mut visited = 0;
        for id in 0..self.buckets.len() - 1 {
            let cut = [id / stride, id % stride];
            visited += self.buckets[id].len();
            if visited > 1_000_000 {
                return Err(invalid("prefix state budget exhausted"));
            }
            for parent in 0..self.buckets[id].len() {
                let t = self.buckets[id][parent].clock;
                self.extend(cut, t, parent, s)?;
            }
        }
        Ok(!self.buckets.last().unwrap().is_empty())
    }

    fn trace(&self, s: u64) -> Vec<Wave> {
        let mut cut = self.model.lanes.each_ref().map(Vec::len);
        let mut index = self
            .buckets
            .last()
            .unwrap()
            .iter()
            .enumerate()
            .min_by_key(|(_, v)| v.clock.end)
            .unwrap()
            .0;
        let mut path = vec![];
        while cut != [0, 0] {
            let node = self.buckets[self.model.id(cut)][index];
            let mut order = String::new();
            for k in (0..node.count).rev() {
                let lane = usize::from((node.mask >> k) & 1);
                order.push(if lane == 0 { 's' } else { 'b' });
                cut[lane] -= 1;
            }
            let end_ns = node.clock.end;
            path.push(Wave {
                order,
                prepared_ns: node.prepared,
                publish_ns: end_ns - s,
                end_ns,
            });
            index = node.parent;
        }
        path.reverse();
        path
    }
}

impl Model {
    pub(super) fn probe(&self, p: &envelope::Plan) -> Result<Option<Schedule>, GoalError> {
        let mut space = Space::new(self);
        let s = p.duration(p.probe_ns, 0);
        if !space.run(s)? {
            return Ok(None);
        }
        self.account(p, p.probe_ns, space.trace(s)).map(Some)
    }

    pub(super) fn solve(
        &self,
        p: &envelope::Plan,
    ) -> Result<(Option<Schedule>, Option<Schedule>), GoalError> {
        let mut space = Space::new(self);
        let cost = |ns| p.duration(ns, 0);
        if !space.run(0)? {
            return Ok((None, None));
        }
        let mut left = 0;
        let mut right = p.frame_ns + 1;
        while right - left > 1 {
            let mid = left + (right - left) / 2;
            if space.run(cost(mid))? {
                left = mid;
            } else {
                right = mid;
            }
        }
        let mut witness = |step| {
            let s = cost(step);
            if !space.run(s)? {
                return Err(invalid("inconsistent prefix search"));
            }
            self.account(p, step, space.trace(s)).map(Some)
        };
        let maximum = witness(left)?;
        let probe = if p.probe_ns == left {
            maximum.clone()
        } else if p.probe_ns < left {
            witness(p.probe_ns)?
        } else {
            None
        };
        Ok((maximum, probe))
    }
}
