//! Charge foreground work and index construction against the same generated prefix.
mod verify;

use crate::bench_server::{
    fresh_work, number,
    process::{self, Binary, Service, ServiceOptions, SocketDir},
    protocol::{Connection, Maintenance, StoreId, StoreInfo},
    report::{self, LatencyRow},
    workload::{SEED, Workload},
};
use crate::{Cli, print_json, required};
use qoredb_goals::GoalError;
use serde::Serialize;
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};
use verify::Progress;

type Result<T> = std::result::Result<T, GoalError>;

fn ensure(ok: bool, reason: &str) -> Result<()> {
    if !ok {
        return Err(GoalError::Invalid(reason.into()));
    }
    Ok(())
}

#[derive(Serialize, Clone, Copy, Debug, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Policy {
    Off,
    Prebuilt,
    Auto,
}

impl Policy {
    fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Prebuilt => "prebuilt",
            Self::Auto => "auto",
        }
    }
}

struct Case {
    bin: Binary,
    dir: PathBuf,
    sockets: SocketDir,
    plan: Workload,
    policy: Maintenance,
    deadline: Instant,
}

#[derive(Serialize)]
struct Sample {
    policy: Policy,
    prebuild_us: u64,
    trigger_us: u64,
    foreground_us: u64,
    commits_per_second: f64,
    commit: LatencyRow,
    point: LatencyRow,
    search: LatencyRow,
    scan_reads: usize,
    indexed_reads: usize,
    decoded_search_bytes: u64,
    final_search_bytes: u64,
    backfill_at_start: u64,
    backfill_at_end: u64,
    drain_us: u64,
    final_state: Progress,
    file_bytes: u64,
}

fn micros(t: Instant) -> u64 {
    u64::try_from(t.elapsed().as_micros()).unwrap_or(u64::MAX)
}

impl Case {
    fn cli(&self, op: &str, args: &[&Path]) -> Result<Value> {
        let mut cmd = vec![op.into()];
        cmd.extend(args.iter().map(|p| p.as_os_str().to_owned()));
        let left = self.deadline.saturating_duration_since(Instant::now());
        ensure(!left.is_zero(), "maintenance comparison deadline")?;
        Ok(process::run_json(self.bin.path(), &cmd, left.min(Duration::from_secs(120)))?.0)
    }

    fn seed(&self) -> Result<(StoreId, Value)> {
        let root = self.dir.join("source");
        let input = self.dir.join("prefix.ndjson");
        let mut out = std::io::BufWriter::new(std::fs::File::create(&input)?);
        for i in 0..self.plan.operations {
            writeln!(out, "{}", serde_json::to_string(&self.plan.commit(0, i))?)?;
        }
        out.flush()?;
        let init = self.cli("init", &[&root])?;
        let info: StoreInfo = serde_json::from_value(init["info"].clone())?;
        let ingest = self.cli("ingest", &[&root, &input])?;
        ensure(
            info.head == 0
                && ingest["store_consistent"] == true
                && ingest["failed"] == 0
                && ingest["committed"] == self.plan.operations,
            "could not seed benchmark history",
        )?;
        let package = self.cli("backup", &[&root, &self.dir.join("package")])?;
        Ok((info.store_id, package))
    }

    fn measure(&self, policy: Policy, id: StoreId, package: &Value) -> Result<Sample> {
        let root = self.dir.join(policy.name());
        let restored = self.cli("restore", &[&self.dir.join("package"), &root])?;
        let file = root.join("store.qdb");
        let (hash, bytes) = crate::check_store::process::sha256_file(&file)?;
        ensure(
            restored == *package
                && restored["sha256"] == hash
                && restored["physical_bytes"] == bytes,
            "control store differs from backup",
        )?;
        let n = self.plan.operations as u64;
        let prebuild_us = if policy == Policy::Prebuilt {
            let started = Instant::now();
            let p = self.cli("index", &[&root])?;
            ensure(
                p["complete"] == true && p["through"] == n,
                "prebuild did not cover the prefix",
            )?;
            micros(started)
        } else {
            0
        };
        let options = ServiceOptions {
            max_clients: 4,
            serial: false,
            group_size: 1,
            maintenance: (policy == Policy::Auto).then(|| self.policy.clone()),
        };
        let mut server = Service::start(
            self.bin.path(),
            &root,
            &self.sockets.socket(policy.name())?,
            options,
            &self.dir.join(format!("{}.log", policy.name())),
            self.deadline,
        )?;
        ensure(
            server.ready().store_id == id,
            "wrong store opened by service",
        )?;
        let mut client = Connection::connect(server.socket(), self.deadline)?;
        let mut observer = Connection::connect(server.socket(), self.deadline)?;
        let initial = client.info()?;
        ensure(
            initial.head == n && initial.store_id == id,
            "wrong benchmark seed",
        )?;
        let mut queries = verify::Queries::new(&self.plan, id);
        let start = Instant::now();
        for _ in 0..3 {
            queries.probe(&mut observer, n, Some(policy == Policy::Prebuilt))?;
        }
        let trigger_us = micros(start);
        let before = Progress::read(&mut observer, id, n, policy, &self.policy)?;
        if policy == Policy::Auto {
            ensure(
                before.trigger_bytes() == queries.bytes,
                "selective scan cost differs from observed pages",
            )?;
        }
        let mut commits = Vec::new();
        let mut points = Vec::new();
        let start = Instant::now();
        for i in 0..self.plan.operations {
            let req = self.plan.commit(1, i);
            let t = Instant::now();
            let receipt = client.commit(&req)?;
            commits.push(micros(t));
            let seq = n + i as u64 + 1;
            ensure(
                receipt.store_id == id && receipt.sequence == seq && receipt.events == 1,
                "incorrect live write receipt",
            )?;
            let pin = observer.pin(None)?;
            ensure(pin == queries.cut(seq), "commit not visible after ACK")?;
            let t = Instant::now();
            let point = observer.point(&pin, &req.mutations[0].entity)?;
            points.push(micros(t));
            ensure(
                point.is_some_and(|v| {
                    crate::bench_server::replay::matches_point(
                        &v,
                        id,
                        seq,
                        &req.mutations[0].entity,
                        &self.plan.payload(1, i),
                    )
                }),
                "point differs from acknowledged write",
            )?;
            if i % 8 == 0 {
                queries.probe(
                    &mut observer,
                    seq,
                    match policy {
                        Policy::Auto => None,
                        _ => Some(policy == Policy::Prebuilt),
                    },
                )?;
            }
        }
        let foreground_us = micros(start);
        let after = Progress::read(&mut observer, id, 2 * n, policy, &self.policy)?;
        ensure(
            after.text_transactions >= before.text_transactions,
            "maintenance counters rewound during writes",
        )?;
        drop(client);
        let drain = Instant::now();
        let mut final_state = after.clone();
        while final_state.text_pending {
            ensure(
                drain.elapsed() < Duration::from_secs(120),
                "index did not drain within 120 seconds",
            )?;
            std::thread::sleep(Duration::from_millis(5));
            let next = Progress::read(&mut observer, id, 2 * n, policy, &self.policy)?;
            ensure(
                next.text_transactions >= final_state.text_transactions,
                "coverage rewound",
            )?;
            final_state = next;
        }
        let drain_us = micros(drain);
        final_state.verify_complete(policy, &self.plan)?;
        let final_search_bytes =
            queries.probe(&mut observer, 2 * n, Some(policy != Policy::Off))?;
        verify::history(&mut observer, id, &self.plan, &final_state)?;
        ensure(observer.shutdown()?, "shutdown refused")?;
        let time =
            process::SHUTDOWN_TIMEOUT.min(self.deadline.saturating_duration_since(Instant::now()));
        ensure(
            server.await_exit(time)?.is_some_and(|s| s.success()) && !server.socket().exists(),
            "service did not close",
        )?;
        let file_bytes = std::fs::metadata(file)?.len();
        Ok(Sample {
            policy,
            prebuild_us,
            trigger_us,
            foreground_us,
            commits_per_second: n as f64 * 1e6 / foreground_us.max(1) as f64,
            commit: report::summarize("commit", &commits),
            point: report::summarize("point", &points),
            search: report::summarize("search", &queries.latencies),
            scan_reads: queries.scans,
            indexed_reads: queries.indexes,
            decoded_search_bytes: queries.bytes,
            final_search_bytes,
            backfill_at_start: before.text_transactions,
            backfill_at_end: after.text_transactions,
            drain_us,
            final_state,
            file_bytes,
        })
    }
}

pub(crate) fn run(cli: &Cli) -> Result<ExitCode> {
    let plan = Workload {
        clients: 2,
        operations: number(cli, "operations", 128)?,
        payload_bytes: number(cli, "payload-bytes", 2048)?,
        seed: SEED,
    };
    plan.validate()?;
    let policy = Maintenance {
        mode: "auto".into(),
        rows: number(cli, "maintenance-rows", 4)?,
        interval_ms: number(cli, "maintenance-ms", 5)? as u64,
    };
    ensure(
        plan.operations >= 16 && (32..=4096).contains(&plan.payload_bytes),
        "expected 16..=256 operations and 32..=4096 payload bytes",
    )?;
    ensure(
        (1..=16).contains(&policy.rows) && (1..=100).contains(&policy.interval_ms),
        "benchmark requires 1..=16 maintenance rows and 1..=100 ms between batches",
    )?;
    let bin = Binary::trust(required(cli, "bin")?)?;
    let dir = fresh_work(Path::new(required(cli, "work")?))?;
    let sockets = SocketDir::create(&dir)?;
    let case = Case {
        bin,
        dir,
        sockets,
        plan,
        policy,
        deadline: Instant::now() + crate::bench_server::RUN_DEADLINE,
    };
    let mut samples = Vec::new();
    let result = (|| -> Result<()> {
        let (id, package) = case.seed()?;
        for policy in [Policy::Off, Policy::Prebuilt, Policy::Auto] {
            samples.push(case.measure(policy, id, &package)?);
        }
        ensure(
            samples[1].final_search_bytes == samples[2].final_search_bytes
                && samples[0].final_search_bytes > samples[1].final_search_bytes,
            "sparse probe did not separate the two controls",
        )?;
        Ok(())
    })();
    case.bin.verify()?;
    let status = if result.is_ok() { "passed" } else { "failed" };
    let report = json!({"schema":"qoredb-goals/bench-maintenance/v1","status":status,
        "binary":case.bin.artifact(),"workload":case.plan.row(),"maintenance":case.policy,
        "qualification":"none","samples":samples,"failure":result.as_ref().err().map(ToString::to_string)});
    let path = case.dir.join("report.json");
    std::fs::write(&path, serde_json::to_vec_pretty(&report)?)?;
    if cli.json {
        print_json(&report)?;
    } else {
        for s in &samples {
            println!(
                "{}: {:.1} commits/s, commit p95 {} us, point p95 {} us, search {} scan / {} index, backfill {} -> {} -> {} positions, {} file bytes",
                s.policy.name(),
                s.commits_per_second,
                s.commit.p95_us,
                s.point.p95_us,
                s.scan_reads,
                s.indexed_reads,
                s.backfill_at_start,
                s.backfill_at_end,
                s.final_state.text_transactions,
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
