//! Matched, alternating comparisons of one frame tree and online range sealing.
mod verify;

use crate::bench_server::{
    matched::{Case, Result, ensure, micros},
    number,
    process::{Service, ServiceOptions},
    protocol::{BranchCut, Connection, Partition, StoreId},
    replay::matches_point,
    report::{LatencyRow, summarize},
    workload::{SEED, Workload},
};
use crate::{Cli, print_json};
use serde::Serialize;
use serde_json::{Value, json};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};
use verify::State;

#[derive(Serialize)]
struct Sample {
    repetition: usize,
    arm: &'static str,
    foreground_us: u64,
    commits_per_second: f64,
    commit: LatencyRow,
    newest_point: LatencyRow,
    seed_point: LatencyRow,
    through_at_start: u64,
    through_at_end: u64,
    drain_us: u64,
    final_state: State,
    reopen_us: u64,
    reopened_seed_point: LatencyRow,
    file_bytes: u64,
}

fn pin(c: &mut Connection, id: StoreId, head: u64) -> Result<BranchCut> {
    let cut = c.pin(None)?;
    ensure(
        cut.store_id == id && cut.branch_id == id && cut.branch == "main" && cut.sequence == head,
        "unexpected published cut",
    )?;
    Ok(cut)
}

fn point(
    c: &mut Connection,
    cut: &BranchCut,
    plan: &Workload,
    namespace: usize,
    i: usize,
) -> Result<u64> {
    let key = plan.entity(namespace, i);
    let sequence = (namespace * plan.operations + i + 1) as u64;
    let start = Instant::now();
    let found = c.point(cut, &key)?;
    let time = micros(start);
    ensure(
        found.is_some_and(|v| {
            matches_point(
                &v,
                cut.store_id,
                sequence,
                &key,
                &plan.payload(namespace, i),
            )
        }),
        "pinned point disagrees with replay",
    )?;
    Ok(time)
}

impl Case<Partition> {
    fn serve(
        &self,
        root: &Path,
        name: &str,
        options: Option<&Partition>,
        id: StoreId,
    ) -> Result<Service> {
        let server = Service::start(
            self.bin.path(),
            root,
            &self.sockets.socket(name)?,
            ServiceOptions {
                max_clients: 4,
                serial: false,
                group_size: 1,
                maintenance: None,
                partition: options.cloned(),
            },
            &self.dir.join(format!("{name}.log")),
            self.deadline,
        )?;
        ensure(server.ready().store_id == id, "wrong restored identity")?;
        Ok(server)
    }

    fn measure(
        &self,
        repetition: usize,
        moving: bool,
        id: StoreId,
        package: &Value,
    ) -> Result<(Sample, Vec<u64>)> {
        let arm = if moving { "sealed" } else { "control" };
        let name = format!("p{repetition}-{arm}");
        let root = self.restore(&name, package)?;
        let options = moving.then_some(&self.policy);
        let mut service = self.serve(&root, &name, options, id)?;
        let mut writer = Connection::connect(service.socket(), self.deadline)?;
        let mut reader = Connection::connect(service.socket(), self.deadline)?;
        let n = self.plan.operations;
        let seed = pin(&mut reader, id, n as u64)?;
        let mut totals = vec![writer.info()?.stored_frame_bytes];
        let mut commits = Vec::with_capacity(n);
        let mut recent = Vec::with_capacity(n);
        let mut old = Vec::with_capacity(n);
        let before = State::observe(&mut reader, id, n as u64, options, None)?;
        let started = Instant::now();
        for i in 0..n {
            let request = self.plan.commit(1, i);
            let t = Instant::now();
            let receipt = writer.commit(&request)?;
            commits.push(micros(t));
            let seq = (n + i + 1) as u64;
            ensure(
                receipt.store_id == id && receipt.sequence == seq && receipt.events == 1,
                "receipt does not match generated order",
            )?;
            let now = pin(&mut reader, id, seq)?;
            recent.push(point(&mut reader, &now, &self.plan, 1, i)?);
            old.push(point(&mut reader, &seed, &self.plan, 0, n - i - 1)?);
            let info = writer.info()?;
            ensure(
                info.store_id == id
                    && info.head == seq
                    && info.events == seq
                    && info.logical_payload_bytes == seq * self.plan.payload_bytes as u64
                    && info.stored_frame_bytes > totals[i],
                "frame or payload accounting changed after ACK",
            )?;
            totals.push(info.stored_frame_bytes);
        }
        let foreground_us = micros(started);
        let head = (2 * n) as u64;
        let mut state = State::observe(&mut reader, id, head, options, None)?;
        state.follows(&before)?;
        let through_at_end = state.through;
        let drain = Instant::now();
        while state.pending {
            ensure(
                drain.elapsed() < Duration::from_secs(120),
                "movement did not drain within 120 seconds",
            )?;
            std::thread::sleep(Duration::from_millis(5));
            let next = State::observe(&mut reader, id, head, options, None)?;
            next.follows(&state)?;
            state = next;
        }
        let drain_us = micros(drain);
        state.check_prefix(&totals)?;
        drop(writer);
        self.stop(&mut service, &mut reader)?;
        drop(reader);
        drop(service);
        let file_bytes = std::fs::metadata(root.join("store.qdb"))?.len();
        let mut service = self.serve(&root, &format!("{name}-reopen"), None, id)?;
        let reopen_us = service.readiness().as_micros() as u64;
        let mut reader = Connection::connect(service.socket(), self.deadline)?;
        State::observe(&mut reader, id, head, None, Some(&state))?;
        let mut reopened = Vec::with_capacity(n);
        for i in (0..n).rev() {
            reopened.push(point(&mut reader, &seed, &self.plan, 0, i)?);
        }
        let repeated = reader.commit(&self.plan.commit(0, 0))?;
        ensure(
            repeated.store_id == id && repeated.sequence == 1 && repeated.events == 1,
            "first position lost its exact retry after reopen",
        )?;
        let info = self.history(&mut reader, id, state.through, state.decoded_bytes)?;
        ensure(
            info.stored_frame_bytes == totals[n],
            "stored frame bytes changed on reopen",
        )?;
        self.stop(&mut service, &mut reader)?;
        let sample = Sample {
            repetition,
            arm,
            foreground_us,
            commits_per_second: n as f64 * 1e6 / foreground_us.max(1) as f64,
            commit: summarize("commit", &commits),
            newest_point: summarize("newest_point", &recent),
            seed_point: summarize("seed_point", &old),
            through_at_start: before.through,
            through_at_end,
            drain_us,
            final_state: state,
            reopen_us,
            reopened_seed_point: summarize("reopened_seed_point", &reopened),
            file_bytes,
        };
        Ok((sample, totals))
    }
}

fn median(data: &[&Sample], metric: impl Fn(&Sample) -> f64) -> f64 {
    let mut values: Vec<_> = data.iter().map(|s| metric(s)).collect();
    values.sort_by(f64::total_cmp);
    (values[(values.len() - 1) / 2] + values[values.len() / 2]) / 2.0
}

fn medians(samples: &[Sample], arm: &str) -> Value {
    let data: Vec<_> = samples.iter().filter(|s| s.arm == arm).collect();
    json!({
        "commits_per_second":median(&data,|s|s.commits_per_second),
        "commit_p95_us":median(&data,|s|s.commit.p95_us as f64),
        "newest_point_p95_us":median(&data,|s|s.newest_point.p95_us as f64),
        "seed_point_p95_us":median(&data,|s|s.seed_point.p95_us as f64),
        "reopened_seed_p95_us":median(&data,|s|s.reopened_seed_point.p95_us as f64),
        "file_bytes":median(&data,|s|s.file_bytes as f64),
        "reopen_us":median(&data,|s|s.reopen_us as f64),
        "drain_us":median(&data,|s|s.drain_us as f64)
    })
}

pub(crate) fn run(cli: &Cli) -> Result<ExitCode> {
    let plan = Workload {
        clients: 2,
        operations: number(cli, "operations", 128)?,
        payload_bytes: number(cli, "payload-bytes", 2048)?,
        seed: SEED,
    };
    plan.validate()?;
    let policy = Partition {
        rows: number(cli, "partition-rows", (plan.operations / 2).min(16))?,
        hot_rows: number(cli, "hot-rows", (plan.operations / 4).min(32))? as u64,
        interval_ms: number(cli, "partition-ms", 5)? as u64,
    };
    let repetitions = number(cli, "repetitions", 3)?;
    ensure(
        (1..=5).contains(&repetitions) && plan.operations >= 16,
        "expected 1..=5 repetitions and 16..=256 operations",
    )?;
    ensure(
        (1..=256).contains(&policy.rows)
            && (1..=100).contains(&policy.interval_ms)
            && policy.hot_rows <= plan.operations as u64
            && policy.hot_rows + policy.rows as u64 <= plan.operations as u64 + 1,
        "expected 1..=256 partition rows and 1..=100 ms; hot rows plus width must not exceed operations + 1",
    )?;
    let case = Case::new(cli, plan, policy)?;
    let mut samples = Vec::new();
    let mut source_hash = Value::Null;
    let result = (|| -> Result<()> {
        let (id, package) = case.seed()?;
        source_hash = package["sha256"].clone();
        let mut reference = None;
        for repetition in 1..=repetitions {
            let first = repetition % 2 == 0;
            for moving in [first, !first] {
                let (sample, totals) = case.measure(repetition, moving, id, &package)?;
                ensure(
                    reference.get_or_insert_with(|| totals.clone()) == &totals,
                    "retained frame byte totals differ across arms or repetitions",
                )?;
                samples.push(sample);
            }
        }
        Ok(())
    })();
    case.bin.verify()?;
    let status = if result.is_ok() { "passed" } else { "failed" };
    let summary = result.is_ok().then(
        || json!({"control":medians(&samples,"control"),"sealed":medians(&samples,"sealed")}),
    );
    let report = json!({
        "schema":"qoredb-goals/bench-partition/v1","status":status,"qualification":"none",
        "binary":case.bin.artifact(),"workload":case.plan.row(),"source_sha256":source_hash,
        "partition":case.policy,"repetitions":repetitions,"samples":samples,"medians":summary,
        "failure":result.as_ref().err().map(ToString::to_string),
    });
    let path = case.dir.join("report.json");
    std::fs::write(&path, serde_json::to_vec_pretty(&report)?)?;
    if cli.json {
        print_json(&report)?;
    } else {
        for s in &samples {
            let p = &s.final_state;
            println!(
                "{} {}: {:.1} commits/s, commit p95 {} us, reopened seed point p95 {} us, sealed {} -> {} -> {} in {} ranges, {} hot rows, {} file bytes",
                s.repetition,
                s.arm,
                s.commits_per_second,
                s.commit.p95_us,
                s.reopened_seed_point.p95_us,
                s.through_at_start,
                s.through_at_end,
                p.through,
                p.partitions,
                p.hot_rows,
                s.file_bytes
            );
        }
        if let Err(e) = &result {
            eprintln!("benchmark failure: {e}");
        }
        println!(
            "{status} · local generated inputs only · {}",
            path.display()
        );
    }
    Ok(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
