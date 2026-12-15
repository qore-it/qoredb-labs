//! Matched, alternating comparisons of one frame tree and online range sealing.
pub(crate) mod tier;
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
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};
use tier::{Binding, Charge, TierPlan};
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
    total_file_bytes: u64,
    allocated_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    tier: Option<Charge>,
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
        tier: Option<&Binding>,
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
                tier: tier.map(|t| t.options(options.is_none())),
                tier_read: None,
                tier_cache_bytes: None,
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
        arm: &'static str,
        id: StoreId,
        package: &Value,
        tier_plan: Option<&TierPlan>,
    ) -> Result<(Sample, Vec<u64>)> {
        let name = format!("p{repetition}-{arm}");
        let root = self.restore(&name, package)?;
        let options = (arm != "control").then_some(&self.policy);
        let binding = tier_plan
            .filter(|_| arm == "tiered")
            .map(|p| p.bind(&name))
            .transpose()?;
        let mut service = self.serve(&root, &name, options, binding.as_ref(), id)?;
        let mut writer = Connection::connect(service.socket(), self.deadline)?;
        let mut reader = Connection::connect(service.socket(), self.deadline)?;
        let n = self.plan.operations;
        let seed = pin(&mut reader, id, n as u64)?;
        let mut totals = vec![writer.info()?.stored_frame_bytes];
        let mut commits = Vec::with_capacity(n);
        let mut recent = Vec::with_capacity(n);
        let mut old = Vec::with_capacity(n);
        let before = State::observe(&mut reader, id, n as u64, options, None)?;
        let tier_start = binding
            .as_ref()
            .map(|t| t.read(&mut reader, id, n as u64, false))
            .transpose()?;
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
        let tier_end = binding
            .as_ref()
            .map(|t| t.read(&mut reader, id, head, false))
            .transpose()?;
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
        let mut tier = match (&binding, tier_start, tier_end) {
            (Some(t), Some(first), Some(end)) => {
                Some(t.drain(&mut reader, first, end, &state, drain)?)
            }
            (None, None, None) => None,
            _ => {
                return Err(qoredb_goals::GoalError::Invalid(
                    "missing tier observation".into(),
                ));
            }
        };
        let drain_us = micros(drain);
        state.check_prefix(&totals)?;
        drop(writer);
        self.stop(&mut service, &mut reader)?;
        drop(reader);
        drop(service);
        let catalog = std::fs::metadata(root.join("store.qdb"))?;
        let file_bytes = catalog.len();
        let mut service =
            self.serve(&root, &format!("{name}-reopen"), None, binding.as_ref(), id)?;
        let reopen_us = service.readiness().as_micros() as u64;
        let mut reader = Connection::connect(service.socket(), self.deadline)?;
        State::observe(&mut reader, id, head, None, Some(&state))?;
        if let (Some(t), Some(cost)) = (&binding, &tier) {
            t.reopened(&mut reader, cost)?;
        }
        let mut reopened = Vec::with_capacity(n);
        for i in (0..n).rev() {
            reopened.push(point(&mut reader, &seed, &self.plan, 0, i)?);
        }
        if let (Some(t), Some(cost)) = (&binding, &mut tier) {
            t.measured_reads(&mut reader, cost)?;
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
        if let (Some(t), Some(cost)) = (&binding, &mut tier) {
            t.inventory(cost, catalog.dev())?;
        }
        let total_file_bytes = file_bytes + tier.as_ref().map_or(0, |t| t.object_bytes);
        let allocated_bytes =
            catalog.blocks() * 512 + tier.as_ref().map_or(0, |t| t.allocated_bytes);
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
            total_file_bytes,
            allocated_bytes,
            tier,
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
        "total_file_bytes":median(&data,|s|s.total_file_bytes as f64),
        "allocated_bytes":median(&data,|s|s.allocated_bytes as f64),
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
    let tier_path = cli.flags.get("tier-work");
    let ms = number(cli, "tier-ms", 5)? as u64;
    ensure(
        (1..=100).contains(&ms) && (!cli.flags.contains_key("tier-ms") || tier_path.is_some()),
        "--tier-ms requires --tier-work and 1..=100 milliseconds",
    )?;
    if let Some(dir) = tier_path {
        TierPlan::validate(crate::required(cli, "work")?, dir)?;
    }
    let case = Case::new(cli, plan, policy)?;
    let tier = tier_path.map(|p| TierPlan::create(p, ms)).transpose()?;
    let (left, right) = if tier.is_some() {
        ("sealed", "tiered")
    } else {
        ("control", "sealed")
    };
    let mut samples = Vec::new();
    let mut source_hash = Value::Null;
    let result = (|| -> Result<()> {
        let (id, package) = case.seed()?;
        source_hash = package["sha256"].clone();
        let mut reference = None;
        for repetition in 1..=repetitions {
            let mut order = [left, right];
            if repetition % 2 == 0 {
                order.reverse();
            }
            let mut layout = None;
            for arm in order {
                let (sample, totals) =
                    case.measure(repetition, arm, id, &package, tier.as_ref())?;
                ensure(
                    reference.get_or_insert_with(|| totals.clone()) == &totals,
                    "retained frame byte totals differ across arms or repetitions",
                )?;
                if tier.is_some() {
                    let first = layout.get_or_insert_with(|| sample.final_state.clone());
                    ensure(
                        first.same_layout(&sample.final_state),
                        "sealed ranges differ between catalog and tier controls",
                    )?;
                }
                samples.push(sample);
            }
        }
        Ok(())
    })();
    case.bin.verify()?;
    let status = if result.is_ok() { "passed" } else { "failed" };
    let summary = result
        .is_ok()
        .then(|| json!({(left):medians(&samples,left),(right):medians(&samples,right)}));
    let report = json!({
        "schema":if tier.is_some() {"qoredb-goals/bench-tier/v1"} else {"qoredb-goals/bench-partition/v1"},
        "tier":tier,"status":status,"qualification":"none",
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
                "{} {}: {:.1} commits/s, commit p95 {} us, reopened seed point p95 {} us, sealed {} -> {} -> {} in {} ranges, {} hot rows, {} catalog / {} total file bytes",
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
                s.file_bytes,
                s.total_file_bytes
            );
            if let Some(t) = &s.tier {
                println!(
                    "  tier {} -> {} -> {} positions, {} object bytes, {} bytes for seed lookups, different filesystem: {}",
                    t.through_at_start,
                    t.through_at_end,
                    p.through,
                    t.object_bytes,
                    t.reopened_point_bytes,
                    t.different_filesystem
                );
            }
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
