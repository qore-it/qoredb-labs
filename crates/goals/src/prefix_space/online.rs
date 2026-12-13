use super::{Clock, GoalError, Model, Schedule, Wave, envelope, invalid};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Rule {
    Greedy,
    Lead,
    Fill,
}

impl Model {
    pub(super) fn dispatch(
        &self,
        p: &envelope::Plan,
        timer: u64,
        rule: Rule,
    ) -> Result<Option<Schedule>, GoalError> {
        let s = p.duration(p.probe_ns, 0);
        let mut t = Clock::default();
        let mut cut = [0, 0];
        let mut path = vec![];
        while self.id(cut) + 1 < self.expiry.len() {
            let mut by = self.expiry[self.id(cut)];
            let mut after = cut;
            let mut now = self.start(t, s);
            let mut prepared = now;
            let mut hot = false;
            let mut alarm = u64::MAX;
            let mut order = String::new();
            let alone = rule != Rule::Greedy
                && cut == [0, 0]
                && self.lanes[1].first().is_some_and(|j| j.ready == 0);
            while order.len() < self.width {
                let mut next = None;
                let mut event = u64::MAX;
                for side in [1usize, 0] {
                    if alone && side == 0 {
                        continue;
                    }
                    let Some(&j) = self.lanes[side].get(after[side]) else {
                        continue;
                    };
                    let Some(ready) = Self::release(j, t, cut, hot) else {
                        continue;
                    };
                    if ready > now {
                        event = event.min(ready);
                    } else if next.is_none_or(|(d, _)| j.by < d) {
                        next = Some((j.by, side));
                    }
                }
                if let Some((deadline, side)) = next {
                    let j = self.lanes[side][after[side]];
                    now += j.work;
                    if order.is_empty() {
                        alarm = now + timer;
                    }
                    prepared = now;
                    hot |= j.hot;
                    after[side] += 1;
                    by = by.min(deadline);
                    order.push(if side == 0 { 's' } else { 'b' });
                    if alone {
                        break;
                    }
                } else if !order.is_empty()
                    && (event > alarm.max(t.end) || rule == Rule::Lead && event == t.end)
                {
                    now = now.max(alarm);
                    break;
                } else if event != u64::MAX {
                    now = event;
                } else {
                    return Err(invalid("no eligible head"));
                }
            }
            let publish_ns = now.max(t.end);
            let end_ns = publish_ns + s;
            if end_ns > by {
                return Ok(None);
            }
            path.push(Wave {
                order,
                prepared_ns: prepared,
                publish_ns,
                end_ns,
            });
            t = self.next(t, cut, hot, after[1] > cut[1], end_ns);
            cut = after;
        }
        self.account(p, p.probe_ns, path).map(Some)
    }
}
