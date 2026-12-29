use super::{metrics::Sample, reads::Read, *};
use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
};

pub(super) struct Clock {
    pub start: Instant,
    pub id: StoreId,
    pub plan: Plan,
    pub latest: AtomicU64,
    deadline: Instant,
    cancel: AtomicBool,
    failed: Mutex<Option<String>>,
}

impl Clock {
    pub fn wait(&self, due: u64) -> Result<()> {
        let remaining =
            (self.start + Duration::from_micros(due)).saturating_duration_since(Instant::now());
        if !remaining.is_zero() {
            thread::sleep(remaining);
        }
        ensure(Instant::now() < self.deadline, "backfill workload deadline")?;
        ensure(!self.cancel.load(Ordering::Acquire), "worker stopped")
    }

    fn guard<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        let result = f();
        if let Err(e) = &result {
            self.failed
                .lock()
                .unwrap()
                .get_or_insert_with(|| e.to_string());
            self.cancel.store(true, Ordering::Release);
        }
        result
    }
}

#[derive(Serialize, serde::Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub(super) struct Ack {
    pub slot: u64,
    pub sequence: u64,
    pub due: u64,
    pub issue: u64,
    pub done: u64,
}

fn writer(clock: &Clock, lane: u64, mut c: Connection, path: PathBuf) -> Result<Vec<Ack>> {
    let mut log = BufWriter::new(File::create_new(path)?);
    let mut acks = Vec::new();
    let mut previous = SEED;
    for pos in (lane..clock.plan.count()).step_by(8) {
        let due = clock.plan.due(pos);
        let slot = SEED + pos;
        let request = model::request(slot);
        clock.wait(due)?;
        let issue = micros(clock.start);
        let receipt = c.commit(&request).map_err(|e| {
            GoalError::Invalid(format!("slot {slot}: outcome unknown; do not retry: {e}"))
        })?;
        let done = micros(clock.start);
        let sequence = receipt.sequence;
        ensure(
            receipt.store_id == clock.id
                && receipt.events == 2
                && sequence > previous
                && sequence <= SEED + clock.plan.count(),
            "invalid or non-monotonic ACK",
        )?;
        previous = sequence;
        clock
            .latest
            .fetch_max((sequence << 32) | slot, Ordering::Release);
        let ack = Ack {
            slot,
            sequence,
            due,
            issue,
            done,
        };
        serde_json::to_writer(&mut log, &ack)?;
        log.write_all(b"\n")?;
        acks.push(ack);
    }
    log.flush()?;
    log.get_ref().sync_all()?;
    Ok(acks)
}

struct Work {
    writes: Vec<Ack>,
    points: Vec<Read>,
    searches: Vec<Read>,
}

fn join<T>(job: thread::ScopedJoinHandle<'_, Result<T>>) -> Result<T> {
    job.join()
        .map_err(|_| GoalError::Invalid("backfill worker panicked".into()))?
}

fn capture(
    clock: &Clock,
    trial: &Trial,
    arm: Arm,
    server: &Service,
    observer: &mut Connection,
    samples: &mut Vec<Sample>,
    mut clients: Vec<Connection>,
) -> Result<Work> {
    let point = clients.pop().unwrap();
    let search = clients.pop().unwrap();
    let data = thread::scope(|scope| -> Result<Work> {
        let p = scope.spawn(move || clock.guard(|| reads::points(clock, point)));
        let s = scope.spawn(move || clock.guard(|| reads::searches(clock, search)));
        let mut workers = Vec::new();
        for (i, c) in clients.into_iter().enumerate() {
            let path = trial.dir.join(format!("{}-{i}.ndjson", arm.name()));
            workers.push(scope.spawn(move || clock.guard(|| writer(clock, i as u64, c, path))));
        }
        let mut tick = 1;
        clock.guard(|| {
            loop {
                clock.wait(tick * 250_000)?;
                let sample = metrics::observe(observer, server.pid(), clock, arm)?;
                let end = sample.t >= clock.plan.horizon();
                metrics::record(samples, sample)?;
                if end
                    && p.is_finished()
                    && s.is_finished()
                    && workers.iter().all(|w| w.is_finished())
                {
                    break;
                }
                // Do not interpolate or replay skipped observation times.
                tick = micros(clock.start) / 250_000 + 1;
            }
            Ok(())
        })?;
        let mut writes = Vec::new();
        for worker in workers {
            writes.extend(join(worker)?);
        }
        Ok(Work {
            writes,
            points: join(p)?,
            searches: join(s)?,
        })
    });
    if let Some(error) = clock.failed.lock().unwrap().take() {
        return Err(GoalError::Invalid(error));
    }
    data
}

pub(super) fn ordered(acks: &[Ack], plan: Plan) -> Result<Vec<u64>> {
    ensure(
        acks.len() == plan.count() as usize,
        "missing acknowledgements",
    )?;
    let mut order = (0..SEED).collect::<Vec<_>>();
    order.resize((SEED + plan.count()) as usize, u64::MAX);
    let mut seen = vec![false; acks.len()];
    for a in acks {
        ensure(
            (SEED..SEED + plan.count()).contains(&a.slot)
                && a.sequence > SEED
                && a.sequence <= SEED + plan.count(),
            "unexpected receipt identity",
        )?;
        let index = (a.slot - SEED) as usize;
        let cell = &mut order[(a.sequence - 1) as usize];
        ensure(
            !seen[index]
                && *cell == u64::MAX
                && a.due == plan.due(index as u64)
                && a.issue >= a.due
                && a.done >= a.issue,
            "duplicate ACK or shifted arrival",
        )?;
        *cell = a.slot;
        seen[index] = true;
    }
    Ok(order)
}

fn drain(
    clock: &Clock,
    arm: Arm,
    pid: u32,
    c: &mut Connection,
    samples: &mut Vec<Sample>,
) -> Result<u64> {
    let start = Instant::now();
    let deadline = clock.deadline.min(start + Duration::from_secs(360));
    loop {
        let next = metrics::observe(c, pid, clock, arm)?;
        ensure(
            next.head == SEED + clock.plan.count(),
            "unexpected publication during final drain",
        )?;
        let debt = next.debt;
        metrics::record(samples, next)?;
        if debt == 0 {
            return Ok(micros(start));
        }
        let left = deadline.saturating_duration_since(Instant::now());
        ensure(
            !left.is_zero(),
            "text debt outlived the separate drain budget",
        )?;
        thread::sleep(left.min(Duration::from_millis(200)));
    }
}

fn reconcile(c: &mut Connection, id: StoreId, work: &Work, plan: Plan) -> Result<Value> {
    for ack in work.writes.iter().filter(|a| a.slot < SEED + 8) {
        let reply = c.commit(&model::request(ack.slot))?;
        ensure(
            reply.store_id == id && reply.sequence == ack.sequence && reply.events == 2,
            "post-load retry changed a receipt",
        )?;
    }
    let head = SEED + plan.count();
    let info = c.info()?;
    let stats = c.call(json!({"op":"commit_stats"}))?;
    ensure(
        info.store_id == id
            && info.head == head
            && info.events == 2 * head
            && info.logical_payload_bytes == head * 50_000
            && stats["positions"] == plan.count()
            && stats["requests"] == plan.count() + 8
            && stats["replays"] == 8
            && stats["group_size"] == 8
            && stats["rejected"] == 0
            && stats["failed"] == 0,
        "publication totals or retry counters disagree",
    )?;
    reads::final_answers(c, id, head)?;
    Ok(stats)
}

pub(super) fn run(
    trial: &Trial,
    server: &Service,
    arm: Arm,
    id: StoreId,
) -> Result<(Value, Vec<u64>, Vec<Sample>)> {
    let open = || -> Result<Connection> {
        let mut c = Connection::connect(server.socket(), trial.deadline)?;
        let info = c.info()?;
        ensure(
            info.store_id == id
                && info.head == SEED
                && info.events == SEED * 2
                && info.logical_payload_bytes == SEED * 50_000,
            "incorrect seeded history",
        )?;
        Ok(c)
    };
    let mut observer = open()?;
    let clients = (0..10).map(|_| open()).collect::<Result<Vec<_>>>()?;
    let clock = Clock {
        start: Instant::now(),
        id,
        plan: trial.plan,
        deadline: trial.deadline,
        latest: AtomicU64::new((SEED << 32) | (SEED - 1)),
        cancel: AtomicBool::new(false),
        failed: Mutex::new(None),
    };
    let first = metrics::observe(&mut observer, server.pid(), &clock, arm)?;
    ensure(
        first.head == SEED && (first.debt == 0) == (arm == Arm::Covered),
        "catch-up must start with debt, covered control without it",
    )?;
    let mut samples = vec![first];
    let work = capture(
        &clock,
        trial,
        arm,
        server,
        &mut observer,
        &mut samples,
        clients,
    );
    let path = |name| trial.dir.join(format!("{}-{name}.json", arm.name()));
    if work.is_err() {
        save(&path("partial"), &samples)?;
    }
    let work = work?;
    let order = ordered(&work.writes, trial.plan)?;
    let boundary = metrics::observe(&mut observer, server.pid(), &clock, arm)?;
    let debt = boundary.debt;
    let sampled_us = boundary.t;
    metrics::record(&mut samples, boundary)?;
    let drained = drain(&clock, arm, server.pid(), &mut observer, &mut samples);
    let trace_pin = save(&path("samples"), &samples)?;
    let drain_us = drained?;
    let counters = reconcile(&mut observer, id, &work, trial.plan)?;
    let summary = metrics::summarize_load(trial.plan, arm, &work.writes, &samples)?;
    let read_summary = reads::summary(trial.plan, &work.points, &work.searches)?;
    let call_pin = save(
        &path("calls"),
        &json!({"acks":work.writes,"searches":work.searches,"points":work.points}),
    )?;
    let value = json!({"load":summary,"reads":read_summary,"boundary_debt":debt,
        "boundary_us":sampled_us,"drain_us":drain_us,"commit_stats":counters,
        "samples_sha256":trace_pin,"calls_sha256":call_pin});
    Ok((value, order, samples))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn admission_schedule_survives_reordering_but_not_censoring() {
        let p = Plan {
            rate: 600,
            seconds: 2,
            arms: Arms::Standard([Arm::Default, Arm::Fast, Arm::Covered]),
            pattern: Pattern::Uniform,
        };
        let mut acks = (0..p.count())
            .map(|n| {
                let due = n * 1_000_000 / p.rate;
                Ack {
                    slot: SEED + n,
                    sequence: SEED + n + 1,
                    due,
                    issue: due + 100,
                    done: due + 200,
                }
            })
            .collect::<Vec<_>>();
        acks.swap(0, 1);
        assert!(ordered(&acks, p).is_ok());
        acks[1].due += 1;
        assert!(ordered(&acks, p).is_err());
        acks[1] = acks[0];
        assert!(ordered(&acks, p).is_err());
        assert!(ordered(&acks[1..], p).is_err());
    }
}
