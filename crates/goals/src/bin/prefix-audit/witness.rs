use qoredb_goals::{
    envelope::Plan,
    prefix_space::{Schedule, Wave},
};
use serde_json::{Value, json};

struct Replay<'a> {
    plan: &'a Plan,
    name: &'a str,
    offers: Vec<(u64, u64)>,
    marked: Vec<usize>,
    observed: Vec<u64>,
    bulk: Option<u64>,
    cut: [usize; 2],
    publisher: u64,
    closed: u64,
    freed: u64,
    peak: u64,
    private: usize,
    overlap: u64,
    work: u64,
    worst: [u64; 2],
    gated: u64,
    shared_hot: u64,
    max_lag: u64,
}

impl<'a> Replay<'a> {
    fn new(p: &'a Plan, name: &'a str) -> Self {
        let mut offers: Vec<_> = p
            .lanes
            .iter()
            .flatten()
            .map(|j| (j.at_ns, j.held_bytes))
            .collect();
        offers.sort_unstable();
        let mut total = 0;
        for (_, n) in &mut offers {
            total += *n;
            *n = total;
        }
        Self {
            plan: p,
            name,
            offers,
            marked: p.lanes[0]
                .iter()
                .enumerate()
                .filter_map(|(i, j)| j.hot.then_some(i))
                .collect(),
            observed: vec![],
            bulk: None,
            cut: [0, 0],
            publisher: 0,
            closed: 0,
            freed: 0,
            peak: 0,
            private: 0,
            overlap: 0,
            work: 0,
            worst: [0; 2],
            gated: 0,
            shared_hot: 0,
            max_lag: 0,
        }
    }

    fn ready(&self, lane: usize, i: usize) -> Option<(u64, bool)> {
        let j = self.plan.lanes[lane].get(i)?;
        let mut r = j.ready_ns;
        let mut client = false;
        if j.after_other > 0 {
            r = r.max(self.bulk?);
        }
        if j.hot {
            let ord = self.marked.binary_search(&i).ok()?;
            if ord > 0 {
                let gap = match self.name {
                    "Public" | "Cut" => Some(0),
                    "Client" => Some(8000),
                    "Turn" => Some(24000),
                    "Mixed" if ord % 4 == 0 => Some(24000),
                    _ => None,
                };
                if let Some(delay) = gap {
                    r = r.max(*self.observed.get(ord - 1)? + delay);
                    client = delay > 0;
                }
            }
        }
        Some((r, client))
    }

    fn advance(&mut self, w: &Wave, service: u64, online: bool) -> Result<(), String> {
        let cap = if self.name == "Solo" { 1 } else { 8 };
        if w.order.is_empty() || w.order.len() > cap {
            return Err("wrong position count".into());
        }
        let mut due = self.plan.frame_ns;
        let mut items = vec![];
        let late = matches!(self.name, "Cut" | "Fold" | "Free");
        let mut now = if late || self.name == "Stream" {
            self.closed
        } else {
            self.publisher
        };
        let mut cursor = self.cut;
        let mut bytes = 0;
        let mut marked = 0;
        for c in w.order.bytes() {
            let lane = match c {
                b'b' => 1,
                b's' => 0,
                _ => return Err("invalid order".into()),
            };
            let i = cursor[lane];
            let (r, client) = self.ready(lane, i).ok_or("unreleased input or extra job")?;
            let j = self.plan.lanes[lane][i];
            if late {
                now = now.max(r);
            }
            marked += usize::from(j.hot);
            if client {
                self.gated += 1;
                self.max_lag = self.max_lag.max(r - j.at_ns);
            }
            let cost = if self.name == "Free" {
                0
            } else {
                (j.serial_ns * 5).div_ceil(4)
            };
            items.push((r, cost, j.at_ns, lane));
            due = due.min(j.by_ns);
            bytes += j.held_bytes;
            cursor[lane] += 1;
        }
        let mut private = 0;
        for &(r, work, _, _) in &items {
            let start = now.max(r);
            now = start + work;
            self.work += work;
            if start < self.closed {
                private += 1;
                self.overlap += self.closed.min(now) - start;
            }
        }
        let publish = self.closed.max(now);
        if w.prepared_ns != now
            || w.publish_ns < publish
            || (!online && w.publish_ns != publish)
            || w.publish_ns.checked_add(service) != Some(w.end_ns)
            || w.end_ns > due
        {
            return Err("bad worker, publication or deadline".into());
        }
        self.private = self.private.max(private);
        self.shared_hot += marked.saturating_sub(1) as u64;
        for &(_, _, at, side) in &items {
            self.worst[side] = self.worst[side].max(w.end_ns + 8000 - at);
        }
        let n = self.offers.partition_point(|&(t, _)| t < w.end_ns);
        let before = self.offers[..n].last().map_or(0, |e| e.1);
        self.peak = self.peak.max(before.saturating_sub(self.freed));
        if self.peak > self.plan.hold_bytes {
            return Err("pending overflow".into());
        }
        self.freed += bytes;
        if cursor[1] > 0 && self.bulk.is_none() {
            self.bulk = Some(w.end_ns);
        }
        self.observed.extend(std::iter::repeat_n(w.end_ns, marked));
        self.cut = cursor;
        self.publisher = w.publish_ns;
        self.closed = w.end_ns;
        Ok(())
    }

    fn complete(&self) -> bool {
        self.cut == self.plan.lanes.each_ref().map(Vec::len)
    }

    // Independently coalesce released FIFO heads, revisiting at the next release or alarm.
    fn causal(&self, timer: u64, rule: &str) -> Result<Wave, String> {
        if rule != "Greedy" && self.cut == [0, 0] && self.ready(1, 0) == Some((0, false)) {
            let done = (self.plan.lanes[1][0].serial_ns * 5).div_ceil(4);
            return Ok(Wave {
                order: "b".into(),
                prepared_ns: done,
                publish_ns: done,
                end_ns: done + 40000,
            });
        }
        let mut cursor = self.cut;
        let mut cpu = self.publisher;
        let mut done = cpu;
        let mut order = String::new();
        let mut limit = None;
        while order.len() < 8 {
            let heads: Vec<_> = (0..2)
                .filter_map(|lane| {
                    let i = cursor[lane];
                    let (at, _) = self.ready(lane, i)?;
                    Some((at, self.plan.lanes[lane][i].by_ns, 1 - lane))
                })
                .collect();
            let release = heads.iter().map(|x| x.0).min().unwrap_or(u64::MAX);
            if release > cpu
                && limit.is_some_and(|t| release > t || rule == "Lead" && release == self.closed)
            {
                cpu = cpu.max(limit.unwrap());
                break;
            }
            cpu = cpu.max(release);
            let (_, _, reverse) = heads
                .iter()
                .filter(|h| h.0 <= cpu)
                .min_by_key(|h| (h.1, h.2))
                .ok_or("stuck")?;
            let lane = 1 - reverse;
            cpu += (self.plan.lanes[lane][cursor[lane]].serial_ns * 5).div_ceil(4);
            order.push(if lane == 1 { 'b' } else { 's' });
            limit.get_or_insert(self.closed.max(cpu + timer));
            done = cpu;
            cursor[lane] += 1;
        }
        let publish_ns = cpu.max(self.closed);
        Ok(Wave {
            order,
            prepared_ns: done,
            publish_ns,
            end_ns: publish_ns + 40000,
        })
    }
}

pub(super) fn check(p: &Plan, name: &str, s: &Schedule, online: bool) -> Result<Value, String> {
    if s.step_ns > p.frame_ns {
        return Err("impossible step".into());
    }
    let fixed = (5 * s.step_ns).div_ceil(4);
    let mut r = Replay::new(p, name);
    for w in &s.waves {
        r.advance(w, fixed, online)?;
    }
    if !r.complete()
        || (
            r.closed,
            r.peak,
            r.private,
            r.work,
            r.overlap,
            fixed * s.waves.len() as u64,
        ) != (
            s.end_ns,
            s.peak_bytes,
            s.private_positions as usize,
            s.work_ns,
            s.overlap_ns,
            s.publication_ns,
        )
    {
        return Err("wrong witness totals".into());
    }
    Ok(
        json!({"step":s.step_ns,"end":s.end_ns,"waves":s.waves.len(),"held":s.peak_bytes,
        "private":s.private_positions,"work":s.work_ns,"authority":s.publication_ns,"overlap":s.overlap_ns,
        "max_reply":r.worst,"gated":r.gated,"shared_hot":r.shared_hot,"max_input_lag":r.max_lag}),
    )
}

pub(super) fn timer(
    p: &Plan,
    name: &str,
    timer: u64,
    rule: &str,
    s: &Option<Schedule>,
) -> Result<Value, String> {
    let mut sim = Replay::new(p, name);
    let mut n = 0;
    while !sim.complete() {
        let next = sim.causal(timer, rule)?;
        if let Err(e) = sim.advance(&next, 40000, true) {
            if s.is_none()
                && (e == "pending overflow" || e == "bad worker, publication or deadline")
            {
                return Ok(Value::Null);
            }
            return Err(format!("timer: {e}"));
        }
        if s.as_ref().is_some_and(|a| a.waves.get(n) != Some(&next)) {
            return Err("wrong causal choice".into());
        }
        n += 1;
    }
    let actual = s.as_ref().ok_or("false causal miss")?;
    if actual.step_ns != 32000 || actual.waves.len() != n {
        return Err("wrong timer price".into());
    }
    check(p, name, actual, true)
}

pub(super) fn fill_digest(p: &Plan) -> Result<Option<String>, String> {
    let mut sim = Replay::new(p, "Pipeline");
    let mut waves = vec![];
    while !sim.complete() {
        let wave = sim.causal(0, "Fill")?;
        if let Err(error) = sim.advance(&wave, 40000, true) {
            if error == "pending overflow" || error == "bad worker, publication or deadline" {
                return Ok(None);
            }
            return Err(error);
        }
        waves.push(wave);
    }
    qoredb_goals::canonical::digest_of(&waves)
        .map(Some)
        .map_err(|e| e.to_string())
}
