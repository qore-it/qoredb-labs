use super::*;
use std::sync::Barrier;
use std::thread;

type Sample = (Instant, Instant, u64);

#[derive(Serialize)]
pub(in super::super) struct Observed {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) placement_prefixes: Vec<Value>,
    pub(super) plan: Value,
    pub(super) frames: Status,
    pub(super) media: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) proofs: Option<ledger::Sample>,
    pub(super) pending: LatencyRow,
    pub(super) held_out: LatencyRow,
    pub(super) hot_tail: LatencyRow,
    pub(super) overlapping_points: u64,
    pub(super) overlapping_held_out: u64,
    pub(super) overlapping_tail: u64,
    pub(super) drain_us: u64,
    pub(super) cpu_ticks: Option<u64>,
    pub(super) high_water_kib: Option<u64>,
}

pub(in super::super) struct Load {
    pub commits: Vec<u64>,
    pub points: Vec<u64>,
    pub observed: Observed,
}

pub(super) fn cpu(pid: u32) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let mut fields = stat.rsplit_once(')')?.1.split_whitespace();
    let user = fields.nth(11)?.parse::<u64>().ok()?;
    user.checked_add(fields.next()?.parse::<u64>().ok()?)
}

pub(super) fn high_water(pid: u32) -> Option<u64> {
    fs::read_to_string(format!("/proc/{pid}/status"))
        .ok()?
        .lines()
        .find_map(|s| s.strip_prefix("VmHWM:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

pub(super) fn commit(c: &mut Connection, h: &History, id: StoreId, i: usize) -> Result<Sample> {
    let start = Instant::now();
    let ack = c.commit(&h.writes[i])?;
    let end = Instant::now();
    let us = micros(start);
    ensure(
        ack.store_id == id && ack.sequence == i as u64 + 1 && ack.events == 1,
        "unexpected demand workload receipt",
    )?;
    Ok((start, end, us))
}

fn probes(
    c: &mut Connection,
    h: &History,
    id: StoreId,
    base: usize,
    hits: &[u8; WIDTH],
) -> Result<Vec<Sample>> {
    let mut samples = Vec::new();
    for (index, count) in hits.iter().enumerate() {
        for _ in 0..*count {
            samples.push(h.timed_point(c, id, base + index)?);
        }
    }
    Ok(samples)
}

fn overlap(points: &[Sample], writes: &[Sample]) -> u64 {
    points
        .iter()
        .filter(|(a, b, _)| writes.iter().any(|(c, d, _)| a < d && c < b))
        .count() as u64
}

fn routed(c: &mut Connection, deadline: Instant, id: StoreId, end: usize) -> Result<()> {
    loop {
        let state = tier::Status::parse(c.tier()?)?;
        ensure(
            state.store_id == id.0
                && state.through <= end as u64
                && state.head == (end + WIDTH) as u64,
            "packing advanced past the protected tail",
        )?;
        if state.through == end as u64 && !state.pending {
            let proofs = Status::parse(c.tier_reads()?)?;
            ensure(
                proofs.mode == "frame"
                    && proofs.through == state.through
                    && proofs.backfill_bytes == 0,
                "publication left a gap in the frame proofs",
            )?;
            break;
        }
        until(deadline)?;
    }
    Ok(())
}

fn latencies(samples: &[Sample]) -> Vec<u64> {
    samples.iter().map(|x| x.2).collect()
}

pub(in super::super) fn drive(
    case: &Case<Partition>,
    h: &History,
    id: StoreId,
    server: &Service,
    c: &mut Connection,
    stream: Stream<'_>,
) -> Result<Load> {
    let trace = stream.trace;
    if let Some(shared) = stream.shared {
        ensure(
            server.ready().share_proofs == Some(shared),
            "proof-sharing readiness mismatch",
        )?;
        ledger::Bill::default().verify(&c.tier_proofs()?, id, WIDTH as u64, 0, shared)?;
    }
    let mut hot = Connection::connect(server.socket(), case.deadline)?;
    let mut cold = Connection::connect(server.socket(), case.deadline)?;
    let mut commits = Vec::new();
    let mut pending = Vec::new();
    let mut held = Vec::new();
    let mut tail = Vec::new();
    let (mut overlapping_points, mut overlapping_held_out, mut overlapping_tail) = (0, 0, 0);
    let mut drain_us = 0;
    let mut placement_prefixes = Vec::new();
    let begin = cpu(server.pid());
    for (r, round) in trace.rounds.iter().enumerate() {
        let base = r * WIDTH;
        let first = base + WIDTH;
        for i in first..first + 2 {
            commits.push(commit(c, h, id, i)?.2);
        }
        let gate = Barrier::new(3);
        let (training, history, recent, writes) = thread::scope(|scope| -> Result<_> {
            let learn = scope.spawn(|| -> Result<_> {
                gate.wait();
                let recent = [
                    h.timed_point(&mut hot, id, first)?,
                    h.timed_point(&mut hot, id, first + 1)?,
                ];
                Ok((probes(&mut hot, h, id, base, &round.before)?, recent))
            });
            let past = scope.spawn(|| {
                gate.wait();
                if r == 0 {
                    Ok(Vec::new())
                } else {
                    probes(&mut cold, h, id, base - WIDTH, &trace.rounds[r - 1].after)
                }
            });
            gate.wait();
            let mut writes = Vec::new();
            for i in first + 2..first + WIDTH - 1 {
                writes.push(commit(c, h, id, i)?);
            }
            let (training, recent) = learn
                .join()
                .map_err(|_| GoalError::Invalid("tail reader panicked".into()))??;
            let history = past
                .join()
                .map_err(|_| GoalError::Invalid("historical reader panicked".into()))??;
            Ok((training, history, recent, writes))
        })?;
        overlapping_points += overlap(&training, &writes);
        overlapping_held_out += overlap(&history, &writes);
        overlapping_tail += overlap(&recent, &writes);
        pending.extend(training);
        tail.extend(recent);
        held.extend(history);
        commits.extend(latencies(&writes));
        commits.push(commit(c, h, id, first + WIDTH - 1)?.2);
        let tick = Instant::now();
        tail.push(h.timed_point(&mut hot, id, first)?);
        tail.push(h.timed_point(&mut hot, id, first + 1)?);
        routed(
            c,
            case.deadline.min(tick + Duration::from_secs(30)),
            id,
            first,
        )?;
        drain_us += micros(tick);
        if stream.layout.is_some() {
            placement_prefixes.push(c.code_placement()?);
        }
    }
    let last = trace.rounds.len() - 1;
    held.extend(probes(
        &mut cold,
        h,
        id,
        last * WIDTH,
        &trace.rounds[last].after,
    )?);
    let cpu_ticks = begin.and_then(|start| cpu(server.pid())?.checked_sub(start));
    let high_water_kib = high_water(server.pid());
    let plan = c.packing_plan()?;
    let frames = Status::parse(c.tier_reads()?)?;
    let media = c.tier_code()?;
    let observed = Observed {
        placement_prefixes,
        proofs: match stream.shared {
            Some(shared) => Some(ledger::Sample {
                shared,
                counters: c.tier_proofs()?,
            }),
            None => None,
        },
        plan,
        frames,
        media,
        drain_us,
        cpu_ticks,
        high_water_kib,
        pending: summarize("pending", &latencies(&pending)),
        held_out: summarize("held_out", &latencies(&held)),
        hot_tail: summarize("hot_tail", &latencies(&tail)),
        overlapping_points,
        overlapping_held_out,
        overlapping_tail,
    };
    let mut points = latencies(&pending);
    points.extend(latencies(&held));
    points.extend(latencies(&tail));
    Ok(Load {
        commits,
        points,
        observed,
    })
}
